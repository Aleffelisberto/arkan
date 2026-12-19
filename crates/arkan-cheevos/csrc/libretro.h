/* Recorte mínimo do libretro.h (licença MIT, github.com/libretro/libretro-common):
 * só o que o rc_libretro.c da rcheevos usa. Os layouts são idênticos aos do
 * original, que o Rust espelha em src/ffi.rs. */
#ifndef LIBRETRO_H__
#define LIBRETRO_H__

#include <stdint.h>
#include <stddef.h>

#define RETRO_MEMORY_SAVE_RAM    0
#define RETRO_MEMORY_RTC         1
#define RETRO_MEMORY_SYSTEM_RAM  2
#define RETRO_MEMORY_VIDEO_RAM   3

struct retro_memory_descriptor
{
   uint64_t flags;
   void *ptr;
   size_t offset;
   size_t start;
   size_t select;
   size_t disconnect;
   size_t len;
   const char *addrspace;
};

struct retro_memory_map
{
   const struct retro_memory_descriptor *descriptors;
   unsigned num_descriptors;
};

#endif
