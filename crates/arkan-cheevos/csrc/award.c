/* Monta a requisição de conquista atrasada (feita offline). Fica em C para
 * reaproveitar a assinatura `v` da própria rcheevos sem espelhar o
 * rc_api_request_t (que tem um buffer interno) em Rust. */
#include "rc_api_runtime.h"

#include <string.h>

static int copy(char* dst, size_t size, const char* src)
{
  size_t n;
  if (!src) src = "";
  n = strlen(src);
  if (n + 1 > size) return 0;
  memcpy(dst, src, n + 1);
  return 1;
}

int arkan_rc_award_request(const char* user, const char* token, uint32_t achievement_id, uint32_t hardcore,
    const char* game_hash, uint32_t seconds_since_unlock, char* url, size_t url_size, char* post, size_t post_size)
{
  rc_api_award_achievement_request_t params;
  rc_api_request_t request;
  int result;

  memset(&params, 0, sizeof(params));
  params.username = user;
  params.api_token = token;
  params.achievement_id = achievement_id;
  params.hardcore = hardcore;
  params.game_hash = game_hash;
  params.seconds_since_unlock = seconds_since_unlock;

  result = rc_api_init_award_achievement_request(&request, &params);
  if (result == RC_OK && !(copy(url, url_size, request.url) && copy(post, post_size, request.post_data)))
    result = RC_INSUFFICIENT_BUFFER;
  rc_api_destroy_request(&request);
  return result;
}
