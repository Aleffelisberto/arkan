/* Calcula o hash do RetroAchievements de um arquivo. Fica em C porque o
 * rc_hash_iterator_t é grande e cheio de #ifdefs: espelhar o layout em Rust
 * seria frágil. */
#include "rc_hash.h"

int arkan_rc_hash(char hash[33], uint32_t console_id, const char* path, rc_hash_message_callback_func on_error)
{
  rc_hash_iterator_t iterator;
  int ok;

  rc_hash_initialize_iterator(&iterator, path, NULL, 0);
  if (on_error)
    iterator.callbacks.error_message = on_error;
  ok = rc_hash_generate(hash, console_id, &iterator);
  rc_hash_destroy_iterator(&iterator);
  return ok;
}
