//! Declarações da parte da API da rcheevos (rc_client.h, rc_libretro.h) que o Arkan usa.
//! Structs lidas só por ponteiro declaram apenas os campos iniciais usados.
#![allow(non_camel_case_types, dead_code)]

use std::ffi::{c_char, c_int, c_void};

pub enum rc_client_t {}
pub enum rc_client_async_handle_t {}

pub const RC_OK: c_int = 0;
pub const RC_NO_GAME_LOADED: c_int = -29;
pub const RC_INVALID_CREDENTIALS: c_int = -34;
pub const RC_EXPIRED_TOKEN: c_int = -35;
pub const RC_NOT_FOUND: c_int = -39;

pub const RC_CONSOLE_NINTENDO_64: u32 = 2;
pub const RC_CONSOLE_SUPER_NINTENDO: u32 = 3;
pub const RC_CONSOLE_GAMEBOY_ADVANCE: u32 = 5;
pub const RC_CONSOLE_PLAYSTATION: u32 = 12;
pub const RC_CONSOLE_PLAYSTATION_2: u32 = 21;
pub const RC_CONSOLE_PSP: u32 = 41;

pub const RC_CLIENT_LOG_LEVEL_WARN: c_int = 2;

pub const RC_CLIENT_EVENT_ACHIEVEMENT_TRIGGERED: u32 = 1;
pub const RC_CLIENT_EVENT_GAME_COMPLETED: u32 = 15;
pub const RC_CLIENT_EVENT_SERVER_ERROR: u32 = 16;
pub const RC_CLIENT_EVENT_DISCONNECTED: u32 = 17;

pub const RC_API_SERVER_RESPONSE_RETRYABLE_CLIENT_ERROR: c_int = -2;

/// Prefixo de `rc_api_request_t`.
#[repr(C)]
pub struct rc_api_request_t {
    pub url: *const c_char,
    pub post_data: *const c_char,
    pub content_type: *const c_char,
}

#[repr(C)]
pub struct rc_api_server_response_t {
    pub body: *const c_char,
    pub body_length: usize,
    pub http_status_code: c_int,
}

/// `rc_client_achievement_t` (rcheevos 12): só lido por ponteiro.
#[repr(C)]
pub struct rc_client_achievement_t {
    pub title: *const c_char,
    pub description: *const c_char,
    pub badge_name: [c_char; 8],
    pub measured_progress: [c_char; 24],
    pub measured_percent: f32,
    pub id: u32,
    pub points: u32,
    pub unlock_time: libc_time_t,
    pub state: u8,
    pub category: u8,
    pub bucket: u8,
    pub unlocked: u8,
    pub rarity: f32,
    pub rarity_hardcore: f32,
    pub type_: u8,
    pub badge_url: *const c_char,
    pub badge_locked_url: *const c_char,
}

/// `time_t` é 64 bits no Linux e no macOS de 64 bits.
pub type libc_time_t = i64;

#[repr(C)]
pub struct rc_client_achievement_bucket_t {
    pub achievements: *const *const rc_client_achievement_t,
    pub num_achievements: u32,
    pub label: *const c_char,
    pub subset_id: u32,
    pub bucket_type: u8,
}

#[repr(C)]
pub struct rc_client_achievement_list_t {
    pub buckets: *const rc_client_achievement_bucket_t,
    pub num_buckets: u32,
}

pub const RC_CLIENT_ACHIEVEMENT_CATEGORY_CORE: c_int = 1;
pub const RC_CLIENT_ACHIEVEMENT_LIST_GROUPING_LOCK_STATE: c_int = 0;

/// `rc_client_game_t` (rcheevos 12).
#[repr(C)]
pub struct rc_client_game_t {
    pub id: u32,
    pub console_id: u32,
    pub title: *const c_char,
    pub hash: *const c_char,
    pub badge_name: *const c_char,
    pub badge_url: *const c_char,
}

/// Prefixo de `rc_client_user_t`.
#[repr(C)]
pub struct rc_client_user_t {
    pub display_name: *const c_char,
    pub username: *const c_char,
    pub token: *const c_char,
    pub score: u32,
    pub score_softcore: u32,
}

#[repr(C)]
pub struct rc_client_server_error_t {
    pub error_message: *const c_char,
    pub api: *const c_char,
    pub result: c_int,
    pub related_id: u32,
}

#[repr(C)]
pub struct rc_client_event_t {
    pub type_: u32,
    pub achievement: *mut rc_client_achievement_t,
    pub leaderboard: *mut c_void,
    pub leaderboard_tracker: *mut c_void,
    pub leaderboard_scoreboard: *mut c_void,
    pub server_error: *mut rc_client_server_error_t,
    pub subset: *mut c_void,
}

/// Escrita pela biblioteca: precisa do layout completo.
#[repr(C)]
#[derive(Default)]
pub struct rc_client_user_game_summary_t {
    pub num_core_achievements: u32,
    pub num_unofficial_achievements: u32,
    pub num_unlocked_achievements: u32,
    pub num_unsupported_achievements: u32,
    pub points_core: u32,
    pub points_unlocked: u32,
    pub beaten_time: i64,
    pub completed_time: i64,
}

pub type rc_client_read_memory_func_t = Option<unsafe extern "C" fn(u32, *mut u8, u32, *mut rc_client_t) -> u32>;
pub type rc_client_server_callback_t = Option<unsafe extern "C" fn(*const rc_api_server_response_t, *mut c_void)>;
pub type rc_client_server_call_t =
    Option<unsafe extern "C" fn(*const rc_api_request_t, rc_client_server_callback_t, *mut c_void, *mut rc_client_t)>;
pub type rc_client_callback_t = Option<unsafe extern "C" fn(c_int, *const c_char, *mut rc_client_t, *mut c_void)>;
pub type rc_client_message_callback_t = Option<unsafe extern "C" fn(*const c_char, *const rc_client_t)>;
pub type rc_client_event_handler_t = Option<unsafe extern "C" fn(*const rc_client_event_t, *mut rc_client_t)>;

/// `struct retro_memory_descriptor` do libretro.h.
#[repr(C)]
pub struct retro_memory_descriptor {
    pub flags: u64,
    pub ptr: *mut c_void,
    pub offset: usize,
    pub start: usize,
    pub select: usize,
    pub disconnect: usize,
    pub len: usize,
    pub addrspace: *const c_char,
}

#[repr(C)]
pub struct retro_memory_map {
    pub descriptors: *const retro_memory_descriptor,
    pub num_descriptors: std::ffi::c_uint,
}

pub const RC_LIBRETRO_MAX_MEMORY_REGIONS: usize = 32;

#[repr(C)]
pub struct rc_libretro_memory_regions_t {
    pub data: [*mut u8; RC_LIBRETRO_MAX_MEMORY_REGIONS],
    pub size: [usize; RC_LIBRETRO_MAX_MEMORY_REGIONS],
    pub total_size: usize,
    pub count: u32,
}

#[repr(C)]
pub struct rc_libretro_core_memory_info_t {
    pub data: *mut u8,
    pub size: usize,
}

pub type rc_libretro_get_core_memory_info_func = Option<unsafe extern "C" fn(u32, *mut rc_libretro_core_memory_info_t)>;
pub type rc_hash_message_callback_func = Option<unsafe extern "C" fn(*const c_char, *const c_void)>;

extern "C" {
    pub fn rc_libretro_memory_init(
        regions: *mut rc_libretro_memory_regions_t,
        mmap: *const retro_memory_map,
        get_core_memory_info: rc_libretro_get_core_memory_info_func,
        console_id: u32,
    ) -> c_int;
    pub fn rc_libretro_memory_read(regions: *const rc_libretro_memory_regions_t, address: u32, buffer: *mut u8, num_bytes: u32) -> u32;

    /// `csrc/award.c`.
    pub fn arkan_rc_award_request(
        user: *const c_char,
        token: *const c_char,
        achievement_id: u32,
        hardcore: u32,
        game_hash: *const c_char,
        seconds_since_unlock: u32,
        url: *mut c_char,
        url_size: usize,
        post: *mut c_char,
        post_size: usize,
    ) -> c_int;

    /// `csrc/hash.c`.
    pub fn arkan_rc_hash(hash: *mut c_char, console_id: u32, path: *const c_char, on_error: rc_hash_message_callback_func) -> c_int;

    pub fn rc_client_begin_load_game(
        client: *mut rc_client_t,
        hash: *const c_char,
        callback: rc_client_callback_t,
        userdata: *mut c_void,
    ) -> *mut rc_client_async_handle_t;
    pub fn rc_client_create(read_memory: rc_client_read_memory_func_t, server_call: rc_client_server_call_t) -> *mut rc_client_t;
    pub fn rc_client_destroy(client: *mut rc_client_t);
    pub fn rc_client_set_hardcore_enabled(client: *mut rc_client_t, enabled: c_int);
    pub fn rc_client_set_userdata(client: *mut rc_client_t, userdata: *mut c_void);
    pub fn rc_client_get_userdata(client: *const rc_client_t) -> *mut c_void;
    pub fn rc_client_get_user_agent_clause(client: *mut rc_client_t, buffer: *mut c_char, size: usize) -> usize;
    pub fn rc_client_enable_logging(client: *mut rc_client_t, level: c_int, callback: rc_client_message_callback_t);
    pub fn rc_client_set_event_handler(client: *mut rc_client_t, handler: rc_client_event_handler_t);
    pub fn rc_client_begin_login_with_token(
        client: *mut rc_client_t,
        username: *const c_char,
        token: *const c_char,
        callback: rc_client_callback_t,
        userdata: *mut c_void,
    ) -> *mut rc_client_async_handle_t;
    pub fn rc_client_begin_identify_and_load_game(
        client: *mut rc_client_t,
        console_id: u32,
        file_path: *const c_char,
        data: *const u8,
        data_size: usize,
        callback: rc_client_callback_t,
        userdata: *mut c_void,
    ) -> *mut rc_client_async_handle_t;
    pub fn rc_client_get_game_info(client: *const rc_client_t) -> *const rc_client_game_t;
    pub fn rc_client_get_user_game_summary(client: *const rc_client_t, summary: *mut rc_client_user_game_summary_t);
    pub fn rc_client_create_achievement_list(client: *mut rc_client_t, category: c_int, grouping: c_int) -> *mut rc_client_achievement_list_t;
    pub fn rc_client_destroy_achievement_list(list: *mut rc_client_achievement_list_t);
    pub fn rc_client_get_user_info(client: *const rc_client_t) -> *const rc_client_user_t;
    pub fn rc_client_do_frame(client: *mut rc_client_t);
    pub fn rc_client_idle(client: *mut rc_client_t);
}
