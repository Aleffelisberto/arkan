/* Interface de log do libretro: o callback é variádico (printf), o que Rust estável
 * não define. Este shim formata a mensagem e entrega o texto pronto ao Rust. */
#include <stdarg.h>
#include <stdio.h>

void arkan_log_line(unsigned level, const char *msg);

void arkan_log_printf(unsigned level, const char *fmt, ...)
{
   char buf[2048];
   va_list ap;
   va_start(ap, fmt);
   vsnprintf(buf, sizeof(buf), fmt, ap);
   va_end(ap);
   arkan_log_line(level, buf);
}
