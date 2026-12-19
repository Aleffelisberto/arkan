//! Contexto Vulkan para cores com renderização por hardware (ParaLLEl PS2, paraLLEl-RDP...).
//!
//! O Arkan cria a instância e o device (ou deixa o core criar, pela interface de
//! negociação do libretro), entrega a interface `retro_hw_render_interface_vulkan` e, a cada
//! frame, copia a imagem que o core apresenta para a CPU. O frame vira o mesmo RGBA8 dos cores
//! por software, então janela, menu, scanlines e o modo `--headless` não mudam.
//!
//! A cópia custa uma ida e volta à GPU por frame; numa imagem de PS2 (até 640x512 na
//! resolução nativa) isso é desprezível. Apresentar a imagem direto no wgpu fica para depois.
//!
//! No macOS o Vulkan vem do MoltenVK (`brew install molten-vk vulkan-loader`).

use crate::ffi;
use crate::Frame;
use ash::vk;
use std::ffi::{c_char, c_void, CStr};
use std::os::raw::c_uint;
use std::sync::atomic::{AtomicBool, AtomicPtr, Ordering};
use std::sync::{Mutex, OnceLock};

// ---------------------------------------------------------------------------
// libretro_vulkan.h
// ---------------------------------------------------------------------------

#[repr(C)]
pub struct RetroVulkanImage {
    pub image_view: vk::ImageView,
    pub image_layout: vk::ImageLayout,
    pub create_info: vk::ImageViewCreateInfo<'static>,
}

#[repr(C)]
#[derive(Default)]
pub struct RetroVulkanContext {
    pub gpu: vk::PhysicalDevice,
    pub device: vk::Device,
    pub queue: vk::Queue,
    pub queue_family_index: u32,
    pub presentation_queue: vk::Queue,
    pub presentation_queue_family_index: u32,
}

type CreateDevice = unsafe extern "C" fn(
    *mut RetroVulkanContext,
    vk::Instance,
    vk::PhysicalDevice,
    vk::SurfaceKHR,
    vk::PFN_vkGetInstanceProcAddr,
    *const *const c_char,
    c_uint,
    *const *const c_char,
    c_uint,
    *const vk::PhysicalDeviceFeatures,
) -> bool;
type CreateInstanceWrapper = unsafe extern "C" fn(*mut c_void, *const vk::InstanceCreateInfo<'_>) -> vk::Instance;
type CreateInstance =
    unsafe extern "C" fn(vk::PFN_vkGetInstanceProcAddr, *const vk::ApplicationInfo<'_>, CreateInstanceWrapper, *mut c_void) -> vk::Instance;
type CreateDeviceWrapper = unsafe extern "C" fn(vk::PhysicalDevice, *mut c_void, *const vk::DeviceCreateInfo<'_>) -> vk::Device;
type CreateDevice2 = unsafe extern "C" fn(
    *mut RetroVulkanContext,
    vk::Instance,
    vk::PhysicalDevice,
    vk::SurfaceKHR,
    vk::PFN_vkGetInstanceProcAddr,
    CreateDeviceWrapper,
    *mut c_void,
) -> bool;

/// `retro_hw_render_context_negotiation_interface_vulkan`. Os campos da v2 só valem
/// se `interface_version >= 2`.
#[repr(C)]
pub struct Negotiation {
    pub interface_type: c_uint,
    pub interface_version: c_uint,
    pub get_application_info: Option<unsafe extern "C" fn() -> *const vk::ApplicationInfo<'static>>,
    pub create_device: Option<CreateDevice>,
    pub destroy_device: Option<unsafe extern "C" fn()>,
    pub create_instance: Option<CreateInstance>,
    pub create_device2: Option<CreateDevice2>,
}

#[repr(C)]
struct RenderInterface {
    interface_type: c_uint,
    interface_version: c_uint,
    handle: *mut c_void,
    instance: vk::Instance,
    gpu: vk::PhysicalDevice,
    device: vk::Device,
    get_device_proc_addr: vk::PFN_vkGetDeviceProcAddr,
    get_instance_proc_addr: vk::PFN_vkGetInstanceProcAddr,
    queue: vk::Queue,
    queue_index: c_uint,
    set_image: unsafe extern "C" fn(*mut c_void, *const RetroVulkanImage, u32, *const vk::Semaphore, u32),
    get_sync_index: unsafe extern "C" fn(*mut c_void) -> u32,
    get_sync_index_mask: unsafe extern "C" fn(*mut c_void) -> u32,
    set_command_buffers: unsafe extern "C" fn(*mut c_void, u32, *const vk::CommandBuffer),
    wait_sync_index: unsafe extern "C" fn(*mut c_void),
    lock_queue: unsafe extern "C" fn(*mut c_void),
    unlock_queue: unsafe extern "C" fn(*mut c_void),
    set_signal_semaphore: unsafe extern "C" fn(*mut c_void, vk::Semaphore),
}

// ---------------------------------------------------------------------------
// Loader
// ---------------------------------------------------------------------------

/// Carrega o loader do Vulkan uma vez. `ARKAN_VULKAN` aponta para outro arquivo
/// (ex.: um `libMoltenVK.dylib` usado direto, sem loader).
fn entry() -> Option<&'static ash::Entry> {
    static ENTRY: OnceLock<Option<ash::Entry>> = OnceLock::new();
    ENTRY
        .get_or_init(|| {
            let mut paths: Vec<String> = std::env::var("ARKAN_VULKAN").into_iter().collect();
            if cfg!(target_os = "macos") {
                // Mesmo lugar onde os cores procuram (Contents/Frameworks no .app): o core e o
                // Arkan precisam usar a mesma biblioteca, senão os handles não conversam.
                if let Some(dir) = std::env::current_exe().ok().and_then(|e| e.parent().map(|p| p.join("../Frameworks"))) {
                    paths.push(dir.join("libvulkan.dylib").to_string_lossy().into_owned());
                    paths.push(dir.join("libMoltenVK.dylib").to_string_lossy().into_owned());
                }
                // o dyld não procura no prefixo do Homebrew por padrão
                for prefix in ["/opt/homebrew", "/usr/local"] {
                    paths.push(format!("{prefix}/lib/libvulkan.1.dylib"));
                    paths.push(format!("{prefix}/lib/libMoltenVK.dylib"));
                }
                paths.push("libvulkan.1.dylib".into());
                paths.push("libMoltenVK.dylib".into());
            } else if cfg!(windows) {
                paths.push("vulkan-1.dll".into());
            } else {
                paths.push("libvulkan.so.1".into());
                paths.push("libvulkan.so".into());
            }
            paths.iter().find_map(|p| unsafe { ash::Entry::load_from(p) }.ok())
        })
        .as_ref()
}

/// O sistema tem Vulkan? Sem ele, o Arkan recusa o pedido de renderização por
/// hardware e o core cai no renderizador por software, se tiver um.
pub fn available() -> bool {
    entry().is_some()
}

fn has_ext(list: &[vk::ExtensionProperties], name: &CStr) -> bool {
    list.iter().any(|e| e.extension_name_as_c_str() == Ok(name))
}

/// Acrescenta `ext` à lista se ainda não estiver lá.
unsafe fn push_ext(exts: &mut Vec<*const c_char>, ext: &'static CStr) {
    if !exts.iter().any(|&p| CStr::from_ptr(p) == ext) {
        exts.push(ext.as_ptr());
    }
}

/// Cria a instância com o que o core pediu, mais o necessário para enxergar o MoltenVK.
unsafe fn create_instance_raw(info: &vk::InstanceCreateInfo<'_>) -> vk::Instance {
    let Some(entry) = entry() else { return vk::Instance::null() };
    let available = entry.enumerate_instance_extension_properties(None).unwrap_or_default();
    let mut exts: Vec<*const c_char> = if info.enabled_extension_count > 0 {
        std::slice::from_raw_parts(info.pp_enabled_extension_names, info.enabled_extension_count as usize).to_vec()
    } else {
        Vec::new()
    };
    let mut flags = info.flags;
    if has_ext(&available, ash::khr::portability_enumeration::NAME) {
        push_ext(&mut exts, ash::khr::portability_enumeration::NAME);
        flags |= vk::InstanceCreateFlags::ENUMERATE_PORTABILITY_KHR;
    }
    if has_ext(&available, ash::khr::get_physical_device_properties2::NAME) {
        push_ext(&mut exts, ash::khr::get_physical_device_properties2::NAME);
    }
    let mut ci = *info;
    ci.flags = flags;
    ci.enabled_extension_count = exts.len() as u32;
    ci.pp_enabled_extension_names = exts.as_ptr();
    match entry.create_instance(&ci, None) {
        Ok(i) => i.handle(),
        Err(e) => {
            eprintln!("vulkan: vkCreateInstance falhou: {e}");
            vk::Instance::null()
        }
    }
}

unsafe extern "C" fn instance_wrapper(_opaque: *mut c_void, info: *const vk::InstanceCreateInfo<'_>) -> vk::Instance {
    if info.is_null() {
        return vk::Instance::null();
    }
    create_instance_raw(&*info)
}

/// Cria o device com o que o core pediu, mais a extensão de portabilidade do MoltenVK.
unsafe fn create_device_raw(instance: &ash::Instance, gpu: vk::PhysicalDevice, info: &vk::DeviceCreateInfo<'_>) -> vk::Device {
    let available = instance.enumerate_device_extension_properties(gpu).unwrap_or_default();
    let mut exts: Vec<*const c_char> = if info.enabled_extension_count > 0 {
        std::slice::from_raw_parts(info.pp_enabled_extension_names, info.enabled_extension_count as usize).to_vec()
    } else {
        Vec::new()
    };
    if has_ext(&available, ash::khr::portability_subset::NAME) {
        push_ext(&mut exts, ash::khr::portability_subset::NAME);
    }
    let mut ci = *info;
    ci.enabled_extension_count = exts.len() as u32;
    ci.pp_enabled_extension_names = exts.as_ptr();
    match instance.create_device(gpu, &ci, None) {
        Ok(d) => d.handle(),
        Err(e) => {
            eprintln!("vulkan: vkCreateDevice falhou: {e}");
            vk::Device::null()
        }
    }
}

unsafe extern "C" fn device_wrapper(gpu: vk::PhysicalDevice, opaque: *mut c_void, info: *const vk::DeviceCreateInfo<'_>) -> vk::Device {
    if opaque.is_null() || info.is_null() {
        return vk::Device::null();
    }
    create_device_raw(&*(opaque as *const ash::Instance), gpu, &*info)
}

// ---------------------------------------------------------------------------
// Contexto
// ---------------------------------------------------------------------------

/// O que o core entregou para o frame atual (`set_image`, `set_command_buffers`...).
#[derive(Default)]
struct Pending {
    image: vk::Image,
    layout: vk::ImageLayout,
    format: vk::Format,
    mip: u32,
    layer: u32,
    wait: Vec<vk::Semaphore>,
    signal: vk::Semaphore,
    cmds: Vec<vk::CommandBuffer>,
}

struct Staging {
    buffer: vk::Buffer,
    memory: vk::DeviceMemory,
    size: u64,
    ptr: *const u8,
    coherent: bool,
}

pub struct Vulkan {
    iface: RenderInterface,
    instance: ash::Instance,
    device: ash::Device,
    gpu: vk::PhysicalDevice,
    queue: vk::Queue,
    destroy_device: Option<unsafe extern "C" fn()>,
    queue_lock: AtomicBool,
    pending: Mutex<Pending>,
    pool: vk::CommandPool,
    readback: Mutex<Readback>,
    warned_format: AtomicBool,
}

/// Leitura dos frames em pipeline: a cópia do frame N vai para a GPU e o que sai é o
/// frame N-1, que já terminou (ou quase). Esperar a cópia do próprio frame N obrigava a
/// CPU a esperar a GPU desenhar o frame inteiro, e a emulação não andava enquanto isso:
/// no PS2 isso custava metade do desempenho (65 contra 120 fps no God of War num M1).
/// O custo é um frame de atraso (16 ms a 60 fps).
struct Readback {
    slots: [Slot; SLOTS],
    /// próximo slot a receber uma cópia
    cur: usize,
}

const SLOTS: usize = 2;

struct Slot {
    cmd: vk::CommandBuffer,
    fence: vk::Fence,
    staging: Option<Staging>,
    /// a cerca foi enviada com uma cópia e ainda não foi esperada
    fence_pending: bool,
    /// frame copiado para o buffer e ainda não entregue: (largura, altura, formato)
    frame: Option<(u32, u32, vk::Format)>,
}

// Os handles Vulkan são usados de uma thread por vez (fila protegida por `queue_lock`).
unsafe impl Send for Vulkan {}
unsafe impl Sync for Vulkan {}

/// Formatos de 32 bits que o Arkan sabe converter para RGBA8.
const FORMATS_4BPP: [vk::Format; 7] = [
    vk::Format::B8G8R8A8_UNORM,
    vk::Format::B8G8R8A8_SRGB,
    vk::Format::R8G8B8A8_UNORM,
    vk::Format::R8G8B8A8_SRGB,
    vk::Format::A8B8G8R8_UNORM_PACK32,
    vk::Format::A8B8G8R8_SRGB_PACK32,
    vk::Format::A2B10G10R10_UNORM_PACK32,
];

/// Tempo total parado esperando a GPU terminar cópias (para o medidor do runtime).
static GPU_WAIT_NS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Quanto tempo o Arkan ficou esperando a GPU desde a última chamada.
pub fn take_gpu_wait() -> std::time::Duration {
    std::time::Duration::from_nanos(GPU_WAIT_NS.swap(0, Ordering::Relaxed))
}

/// Contexto ativo, para o `video_refresh` (que não recebe ponteiro de contexto).
static ACTIVE: AtomicPtr<Vulkan> = AtomicPtr::new(std::ptr::null_mut());

pub fn active() -> Option<&'static Vulkan> {
    let p = ACTIVE.load(Ordering::Acquire);
    (!p.is_null()).then(|| unsafe { &*p })
}

impl Vulkan {
    /// Cria instância, device e fila, respeitando a negociação do core se houver uma.
    pub unsafe fn create(nego: Option<&Negotiation>) -> Result<Box<Vulkan>, String> {
        let entry = entry().ok_or("Vulkan não encontrado (no macOS: brew install molten-vk vulkan-loader)")?;
        let gipa = entry.static_fn().get_instance_proc_addr;
        let nego = nego.filter(|n| n.interface_type == ffi::RETRO_HW_RENDER_CONTEXT_NEGOTIATION_INTERFACE_VULKAN);
        let v2 = nego.filter(|n| n.interface_version >= 2);

        let default_app = vk::ApplicationInfo::default()
            .application_name(c"Arkan")
            .engine_name(c"Arkan")
            .api_version(vk::API_VERSION_1_1);
        let app = nego
            .and_then(|n| n.get_application_info)
            .map(|f| f())
            .filter(|p| !p.is_null())
            .unwrap_or(&default_app);

        let raw_instance = match v2.and_then(|n| n.create_instance) {
            Some(create) => create(gipa, app, instance_wrapper, std::ptr::null_mut()),
            None => create_instance_raw(&vk::InstanceCreateInfo::default().application_info(&*app)),
        };
        if raw_instance == vk::Instance::null() {
            return Err("não foi possível criar a instância Vulkan".into());
        }
        let instance = ash::Instance::load(entry.static_fn(), raw_instance);
        // Daqui em diante, um erro destrói o que já foi criado (device e instância).
        let mut ctx = RetroVulkanContext::default();
        let destroy_device = nego.and_then(|n| n.destroy_device);
        match Self::create_rest(entry, &instance, raw_instance, nego, v2, &mut ctx, destroy_device) {
            Ok(vk) => Ok(vk),
            Err(e) => {
                if ctx.device != vk::Device::null() {
                    if let Some(f) = destroy_device {
                        f();
                    }
                    let device = ash::Device::load(instance.fp_v1_0(), ctx.device);
                    let _ = device.device_wait_idle();
                    device.destroy_device(None);
                }
                instance.destroy_instance(None);
                Err(e)
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    unsafe fn create_rest(
        entry: &ash::Entry,
        instance: &ash::Instance,
        raw_instance: vk::Instance,
        nego: Option<&Negotiation>,
        v2: Option<&Negotiation>,
        ctx: &mut RetroVulkanContext,
        destroy_device: Option<unsafe extern "C" fn()>,
    ) -> Result<Box<Vulkan>, String> {
        let gipa = entry.static_fn().get_instance_proc_addr;

        let gpus = instance.enumerate_physical_devices().map_err(|e| format!("sem GPU Vulkan: {e}"))?;
        let rank = |g: &vk::PhysicalDevice| match instance.get_physical_device_properties(*g).device_type {
            vk::PhysicalDeviceType::DISCRETE_GPU => 0,
            vk::PhysicalDeviceType::INTEGRATED_GPU => 1,
            _ => 2,
        };
        let gpu = *gpus.iter().min_by_key(|g| rank(g)).ok_or("nenhuma GPU com Vulkan")?;
        let props = instance.get_physical_device_properties(gpu);
        eprintln!(
            "vulkan: {} (API {}.{})",
            props.device_name_as_c_str().unwrap_or(c"?").to_string_lossy(),
            vk::api_version_major(props.api_version),
            vk::api_version_minor(props.api_version)
        );

        // Device: o core cria (v2 > v1) ou o Arkan cria um com uma fila gráfica + compute.
        let instance_ptr = instance as *const ash::Instance as *mut c_void;
        let created_by_core = if let Some(create) = v2.and_then(|n| n.create_device2) {
            create(ctx, raw_instance, gpu, vk::SurfaceKHR::null(), gipa, device_wrapper, instance_ptr)
        } else if let Some(create) = nego.and_then(|n| n.create_device) {
            let available = instance.enumerate_device_extension_properties(gpu).unwrap_or_default();
            let mut exts = Vec::new();
            if has_ext(&available, ash::khr::portability_subset::NAME) {
                exts.push(ash::khr::portability_subset::NAME.as_ptr());
            }
            // recursos exigidos: nenhum, mas num ponteiro válido (o RetroArch sempre passa um, e
            // o paraLLEl-RDP do Mupen64Plus-Next o lê sem conferir: com nulo, o core caía)
            let features = vk::PhysicalDeviceFeatures::default();
            create(ctx, raw_instance, gpu, vk::SurfaceKHR::null(), gipa, exts.as_ptr(), exts.len() as c_uint, std::ptr::null(), 0, &features)
        } else {
            false
        };
        if !created_by_core {
            if nego.is_some_and(|n| n.create_device.is_some() || v2.is_some_and(|n| n.create_device2.is_some())) {
                eprintln!("vulkan: o core não criou o device; o Arkan cria um padrão");
            }
            let family = instance
                .get_physical_device_queue_family_properties(gpu)
                .iter()
                .position(|q| q.queue_flags.contains(vk::QueueFlags::GRAPHICS | vk::QueueFlags::COMPUTE))
                .ok_or("a GPU não tem fila gráfica")? as u32;
            let prio = [1.0f32];
            let queues = [vk::DeviceQueueCreateInfo::default().queue_family_index(family).queue_priorities(&prio)];
            let device = create_device_raw(instance, gpu, &vk::DeviceCreateInfo::default().queue_create_infos(&queues));
            if device == vk::Device::null() {
                return Err("não foi possível criar o device Vulkan".into());
            }
            ctx.gpu = gpu;
            ctx.device = device;
            ctx.queue_family_index = family;
        }
        let gpu = if ctx.gpu == vk::PhysicalDevice::null() { gpu } else { ctx.gpu };
        let device = ash::Device::load(instance.fp_v1_0(), ctx.device);
        if ctx.queue == vk::Queue::null() {
            ctx.queue = device.get_device_queue(ctx.queue_family_index, 0);
        }

        let pool = device
            .create_command_pool(
                &vk::CommandPoolCreateInfo::default()
                    .queue_family_index(ctx.queue_family_index)
                    .flags(vk::CommandPoolCreateFlags::RESET_COMMAND_BUFFER),
                None,
            )
            .map_err(|e| e.to_string())?;
        let cmds = device
            .allocate_command_buffers(
                &vk::CommandBufferAllocateInfo::default()
                    .command_pool(pool)
                    .level(vk::CommandBufferLevel::PRIMARY)
                    .command_buffer_count(SLOTS as u32),
            )
            .map_err(|e| e.to_string())?;
        let mut fences = Vec::with_capacity(SLOTS);
        for _ in 0..SLOTS {
            match device.create_fence(&vk::FenceCreateInfo::default(), None) {
                Ok(f) => fences.push(f),
                Err(e) => {
                    for f in fences {
                        device.destroy_fence(f, None);
                    }
                    device.destroy_command_pool(pool, None);
                    return Err(e.to_string());
                }
            }
        }
        let slots: [Slot; SLOTS] = std::array::from_fn(|i| Slot { cmd: cmds[i], fence: fences[i], staging: None, fence_pending: false, frame: None });

        let iface = RenderInterface {
            interface_type: ffi::RETRO_HW_RENDER_INTERFACE_VULKAN,
            interface_version: ffi::RETRO_HW_RENDER_INTERFACE_VULKAN_VERSION,
            handle: std::ptr::null_mut(),
            instance: raw_instance,
            gpu,
            device: ctx.device,
            get_device_proc_addr: instance.fp_v1_0().get_device_proc_addr,
            get_instance_proc_addr: gipa,
            queue: ctx.queue,
            queue_index: ctx.queue_family_index,
            set_image,
            get_sync_index,
            get_sync_index_mask,
            set_command_buffers,
            wait_sync_index,
            lock_queue,
            unlock_queue,
            set_signal_semaphore,
        };
        let mut vk = Box::new(Vulkan {
            iface,
            queue: ctx.queue,
            instance: instance.clone(),
            device,
            gpu,
            destroy_device,
            queue_lock: AtomicBool::new(false),
            pending: Mutex::new(Pending::default()),
            pool,
            readback: Mutex::new(Readback { slots, cur: 0 }),
            warned_format: AtomicBool::new(false),
        });
        vk.iface.handle = &mut *vk as *mut Vulkan as *mut c_void;
        Ok(vk)
    }

    /// Torna este o contexto do `video_refresh` e do `GET_HW_RENDER_INTERFACE`.
    pub fn activate(&mut self) {
        ACTIVE.store(self as *mut Vulkan, Ordering::Release);
    }

    /// Ponteiro para `retro_hw_render_interface_vulkan`.
    pub fn interface(&self) -> *const c_void {
        &self.iface as *const RenderInterface as *const c_void
    }

    fn lock(&self) {
        while self.queue_lock.compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed).is_err() {
            std::hint::spin_loop();
        }
    }

    fn unlock(&self) {
        self.queue_lock.store(false, Ordering::Release);
    }

    /// Garante um buffer de leitura (visível pela CPU) de pelo menos `size` bytes no slot.
    unsafe fn ensure_staging(&self, slot: &mut Slot, size: u64) -> Result<(), vk::Result> {
        if slot.staging.as_ref().is_some_and(|s| s.size >= size) {
            return Ok(());
        }
        if let Some(old) = slot.staging.take() {
            self.device.destroy_buffer(old.buffer, None);
            self.device.free_memory(old.memory, None);
        }
        let buffer = self.device.create_buffer(
            &vk::BufferCreateInfo::default().size(size).usage(vk::BufferUsageFlags::TRANSFER_DST).sharing_mode(vk::SharingMode::EXCLUSIVE),
            None,
        )?;
        let req = self.device.get_buffer_memory_requirements(buffer);
        let mem = self.instance.get_physical_device_memory_properties(self.gpu);
        let pick = |want: vk::MemoryPropertyFlags| {
            (0..mem.memory_type_count).find(|&i| req.memory_type_bits & (1 << i) != 0 && mem.memory_types[i as usize].property_flags.contains(want))
        };
        let host = vk::MemoryPropertyFlags::HOST_VISIBLE;
        let Some(index) = pick(host | vk::MemoryPropertyFlags::HOST_CACHED | vk::MemoryPropertyFlags::HOST_COHERENT)
            .or_else(|| pick(host | vk::MemoryPropertyFlags::HOST_COHERENT))
            .or_else(|| pick(host))
        else {
            self.device.destroy_buffer(buffer, None);
            return Err(vk::Result::ERROR_FEATURE_NOT_PRESENT);
        };
        let coherent = mem.memory_types[index as usize].property_flags.contains(vk::MemoryPropertyFlags::HOST_COHERENT);
        let memory = match self.device.allocate_memory(&vk::MemoryAllocateInfo::default().allocation_size(req.size).memory_type_index(index), None) {
            Ok(m) => m,
            Err(e) => {
                self.device.destroy_buffer(buffer, None);
                return Err(e);
            }
        };
        let mapped = self.device.bind_buffer_memory(buffer, memory, 0).and_then(|()| self.device.map_memory(memory, 0, vk::WHOLE_SIZE, vk::MemoryMapFlags::empty()));
        match mapped {
            Ok(ptr) => {
                slot.staging = Some(Staging { buffer, memory, size, ptr: ptr as *const u8, coherent });
                Ok(())
            }
            Err(e) => {
                self.device.destroy_buffer(buffer, None);
                self.device.free_memory(memory, None);
                Err(e)
            }
        }
    }

    /// Copia a imagem apresentada pelo core (`width` x `height`) para `out` em RGBA8.
    pub fn readback(&self, width: u32, height: u32, out: &mut Frame) -> bool {
        // A imagem continua valendo até o core trocar; semáforos e comandos são de um frame só.
        let p = {
            let mut cur = self.pending.lock().unwrap_or_else(|e| e.into_inner());
            Pending {
                wait: std::mem::take(&mut cur.wait),
                signal: std::mem::take(&mut cur.signal),
                cmds: std::mem::take(&mut cur.cmds),
                ..*cur
            }
        };
        if p.image == vk::Image::null() {
            return false;
        }
        // A cópia supõe 4 bytes por pixel: outro formato escreveria além do buffer na GPU.
        if !FORMATS_4BPP.contains(&p.format) {
            if !self.warned_format.swap(true, Ordering::Relaxed) {
                eprintln!("vulkan: formato {:?} não suportado; frames ignorados", p.format);
            }
            return false;
        }
        // Imagem sem conteúdo definido: não há o que copiar.
        if matches!(p.layout, vk::ImageLayout::UNDEFINED | vk::ImageLayout::PREINITIALIZED) {
            return false;
        }
        match unsafe { self.readback_inner(&p, width, height, out) } {
            Ok(ok) => ok,
            Err(e) => {
                eprintln!("vulkan: falha ao ler o frame: {e}");
                false
            }
        }
    }

    /// Envia a cópia do frame atual e entrega em `out` o frame anterior (já copiado).
    unsafe fn readback_inner(&self, p: &Pending, w: u32, h: u32, out: &mut Frame) -> Result<bool, vk::Result> {
        let mut rb = self.readback.lock().unwrap_or_else(|e| e.into_inner());
        let rb = &mut *rb;
        let cur = rb.cur;
        let prev = (cur + SLOTS - 1) % SLOTS;
        // 1. o slot atual guardava um frame mais antigo, já entregue: só espera ele liberar
        self.wait_slot(&mut rb.slots[cur])?;
        // 2. manda copiar o frame atual
        self.submit_copy(&mut rb.slots[cur], p, w, h)?;
        rb.cur = (cur + 1) % SLOTS;
        // 3. entrega o frame anterior, que a GPU teve um frame inteiro para terminar
        let slot = &mut rb.slots[prev];
        let Some((pw, ph, format)) = slot.frame else { return Ok(false) };
        self.wait_slot(slot)?;
        slot.frame = None;
        let s = slot.staging.as_ref().expect("slot com cópia tem buffer");
        if !s.coherent {
            self.device.invalidate_mapped_memory_ranges(&[vk::MappedMemoryRange::default().memory(s.memory).size(vk::WHOLE_SIZE)])?;
        }
        let size = pw as usize * ph as usize * 4;
        convert(format, std::slice::from_raw_parts(s.ptr, size), pw, ph, out);
        Ok(true)
    }

    /// Espera a cópia do slot terminar (com prazo: um core que nunca sinaliza não pode
    /// congelar a janela para sempre).
    unsafe fn wait_slot(&self, slot: &mut Slot) -> Result<(), vk::Result> {
        if slot.fence_pending {
            // em caso de erro a cerca continua pendente: a próxima volta espera de novo
            let t0 = std::time::Instant::now();
            let res = self.device.wait_for_fences(&[slot.fence], true, 2_000_000_000);
            GPU_WAIT_NS.fetch_add(t0.elapsed().as_nanos() as u64, Ordering::Relaxed);
            res?;
            slot.fence_pending = false;
            self.device.reset_fences(&[slot.fence])?;
        }
        Ok(())
    }

    unsafe fn submit_copy(&self, slot: &mut Slot, p: &Pending, w: u32, h: u32) -> Result<(), vk::Result> {
        // a partir daqui o slot está livre: o que tinha nele já foi entregue (ou fica velho)
        slot.frame = None;
        let size = w as u64 * h as u64 * 4;
        self.ensure_staging(slot, size)?;
        let buf = slot.staging.as_ref().expect("buffer criado acima").buffer;
        let d = &self.device;
        let cmd = slot.cmd;
        let range = vk::ImageSubresourceRange::default()
            .aspect_mask(vk::ImageAspectFlags::COLOR)
            .base_mip_level(p.mip)
            .level_count(1)
            .base_array_layer(p.layer)
            .layer_count(1);
        // Em GENERAL o core pode estar lendo a imagem ao mesmo tempo: a spec proíbe trocar o
        // layout, e a cópia é feita no próprio GENERAL.
        let general = p.layout == vk::ImageLayout::GENERAL;
        let copy_layout = if general { vk::ImageLayout::GENERAL } else { vk::ImageLayout::TRANSFER_SRC_OPTIMAL };

        d.reset_command_buffer(cmd, vk::CommandBufferResetFlags::empty())?;
        d.begin_command_buffer(cmd, &vk::CommandBufferBeginInfo::default().flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT))?;
        let to_src = vk::ImageMemoryBarrier::default()
            .src_access_mask(vk::AccessFlags::MEMORY_WRITE)
            .dst_access_mask(vk::AccessFlags::TRANSFER_READ)
            .old_layout(p.layout)
            .new_layout(copy_layout)
            .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
            .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
            .image(p.image)
            .subresource_range(range);
        d.cmd_pipeline_barrier(cmd, vk::PipelineStageFlags::ALL_COMMANDS, vk::PipelineStageFlags::TRANSFER, vk::DependencyFlags::empty(), &[], &[], &[to_src]);
        let region = vk::BufferImageCopy::default()
            .image_subresource(
                vk::ImageSubresourceLayers::default()
                    .aspect_mask(vk::ImageAspectFlags::COLOR)
                    .mip_level(p.mip)
                    .base_array_layer(p.layer)
                    .layer_count(1),
            )
            .image_extent(vk::Extent3D { width: w, height: h, depth: 1 });
        d.cmd_copy_image_to_buffer(cmd, p.image, copy_layout, buf, &[region]);
        let restore = vk::ImageMemoryBarrier::default()
            .src_access_mask(vk::AccessFlags::TRANSFER_READ)
            .dst_access_mask(vk::AccessFlags::MEMORY_READ | vk::AccessFlags::MEMORY_WRITE)
            .old_layout(copy_layout)
            .new_layout(p.layout)
            .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
            .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
            .image(p.image)
            .subresource_range(range);
        let host = vk::BufferMemoryBarrier::default()
            .src_access_mask(vk::AccessFlags::TRANSFER_WRITE)
            .dst_access_mask(vk::AccessFlags::HOST_READ)
            .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
            .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
            .buffer(buf)
            .size(vk::WHOLE_SIZE);
        d.cmd_pipeline_barrier(
            cmd,
            vk::PipelineStageFlags::TRANSFER,
            vk::PipelineStageFlags::ALL_COMMANDS | vk::PipelineStageFlags::HOST,
            vk::DependencyFlags::empty(),
            &[],
            &[host],
            &[restore],
        );
        d.end_command_buffer(cmd)?;

        let mut cmds = p.cmds.clone();
        cmds.push(cmd);
        // Com set_command_buffers, a spec diz que o frontend não espera semáforo nenhum.
        let wait: &[vk::Semaphore] = if p.cmds.is_empty() { &p.wait } else { &[] };
        let stages = vec![vk::PipelineStageFlags::ALL_COMMANDS; wait.len()];
        let signal: Vec<vk::Semaphore> = (p.signal != vk::Semaphore::null()).then_some(p.signal).into_iter().collect();
        let submit = vk::SubmitInfo::default().wait_semaphores(wait).wait_dst_stage_mask(&stages).command_buffers(&cmds).signal_semaphores(&signal);
        self.lock();
        let res = d.queue_submit(self.queue, &[submit], slot.fence);
        self.unlock();
        res?;
        slot.fence_pending = true;
        slot.frame = Some((w, h, p.format));
        Ok(())
    }
}

/// Converte os pixels lidos da GPU para RGBA8.
fn convert(format: vk::Format, src: &[u8], w: u32, h: u32, out: &mut Frame) {
    out.width = w;
    out.height = h;
    out.rgba.resize(src.len(), 0);
    let px = |o: &mut [u8], f: &dyn Fn(u32) -> u32| {
        for (o, i) in o.chunks_exact_mut(4).zip(src.chunks_exact(4)) {
            let v = u32::from_le_bytes([i[0], i[1], i[2], i[3]]);
            o.copy_from_slice(&f(v).to_le_bytes());
        }
    };
    match format {
        // BGRA → RGBA: troca os canais 0 e 2
        vk::Format::B8G8R8A8_UNORM | vk::Format::B8G8R8A8_SRGB => {
            px(&mut out.rgba, &|v| (v & 0x0000_ff00) | ((v >> 16) & 0xff) | ((v & 0xff) << 16) | 0xff00_0000)
        }
        vk::Format::A2B10G10R10_UNORM_PACK32 => {
            px(&mut out.rgba, &|v| ((v >> 2) & 0xff) | (((v >> 12) & 0xff) << 8) | (((v >> 22) & 0xff) << 16) | 0xff00_0000)
        }
        _ => px(&mut out.rgba, &|v| v | 0xff00_0000),
    }
}

impl Drop for Vulkan {
    fn drop(&mut self) {
        let me = self as *mut Vulkan;
        let _ = ACTIVE.compare_exchange(me, std::ptr::null_mut(), Ordering::AcqRel, Ordering::Relaxed);
        unsafe {
            let _ = self.device.device_wait_idle();
            let rb = self.readback.get_mut().unwrap_or_else(|e| e.into_inner());
            for slot in &mut rb.slots {
                if let Some(s) = slot.staging.take() {
                    self.device.destroy_buffer(s.buffer, None);
                    self.device.free_memory(s.memory, None);
                }
                self.device.destroy_fence(slot.fence, None);
            }
            self.device.destroy_command_pool(self.pool, None);
            if let Some(f) = self.destroy_device {
                f();
            }
            self.device.destroy_device(None);
            self.instance.destroy_instance(None);
        }
    }
}

// ---------------------------------------------------------------------------
// Callbacks da interface
// ---------------------------------------------------------------------------

unsafe fn from_handle<'a>(h: *mut c_void) -> Option<&'a Vulkan> {
    (h as *const Vulkan).as_ref()
}

unsafe extern "C" fn set_image(h: *mut c_void, image: *const RetroVulkanImage, n: u32, sems: *const vk::Semaphore, _src_family: u32) {
    let Some(vk) = from_handle(h) else { return };
    let mut p = vk.pending.lock().unwrap_or_else(|e| e.into_inner());
    // Dois set_image sem video_refresh no meio: os semáforos do primeiro continuam devidos
    // (já vão ser sinalizados), então acumulam em vez de serem descartados.
    if n > 0 && !sems.is_null() {
        p.wait.extend_from_slice(std::slice::from_raw_parts(sems, n as usize));
    }
    match image.as_ref() {
        Some(img) => {
            p.image = img.create_info.image;
            p.layout = img.image_layout;
            p.format = img.create_info.format;
            p.mip = img.create_info.subresource_range.base_mip_level;
            p.layer = img.create_info.subresource_range.base_array_layer;
        }
        None => p.image = vk::Image::null(),
    }
}

unsafe extern "C" fn get_sync_index(_h: *mut c_void) -> u32 {
    0
}

/// Um "swapchain" de uma imagem só: o Arkan espera a cópia terminar a cada frame.
unsafe extern "C" fn get_sync_index_mask(_h: *mut c_void) -> u32 {
    1
}

unsafe extern "C" fn set_command_buffers(h: *mut c_void, n: u32, cmds: *const vk::CommandBuffer) {
    let Some(vk) = from_handle(h) else { return };
    let mut p = vk.pending.lock().unwrap_or_else(|e| e.into_inner());
    p.cmds = if n > 0 && !cmds.is_null() { std::slice::from_raw_parts(cmds, n as usize).to_vec() } else { Vec::new() };
}

/// Nada a esperar: o `readback` já espera a GPU antes de devolver o frame.
unsafe extern "C" fn wait_sync_index(_h: *mut c_void) {}

unsafe extern "C" fn lock_queue(h: *mut c_void) {
    if let Some(vk) = from_handle(h) {
        vk.lock();
    }
}

unsafe extern "C" fn unlock_queue(h: *mut c_void) {
    if let Some(vk) = from_handle(h) {
        vk.unlock();
    }
}

unsafe extern "C" fn set_signal_semaphore(h: *mut c_void, sem: vk::Semaphore) {
    if let Some(vk) = from_handle(h) {
        vk.pending.lock().unwrap_or_else(|e| e.into_inner()).signal = sem;
    }
}
