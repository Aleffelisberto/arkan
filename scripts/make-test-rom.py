#!/usr/bin/env python3
"""Gera uma ROM de SNES mínima (32 KB, LoROM) que só pinta a tela de vermelho.

É nossa, livre e serve para testar o frontend sem nenhum jogo comercial.
Uso: python3 scripts/make-test-rom.py [saida.sfc]
"""
import sys

rom = bytearray(0x8000)
code = bytes([
    0x78,              # SEI
    0x9C, 0x21, 0x21,  # STZ $2121   ; CGRAM endereço 0 (cor de fundo)
    0xA9, 0x1F,        # LDA #$1F
    0x8D, 0x22, 0x21,  # STA $2122   ; cor = vermelho (BGR555 0x001F), byte baixo
    0x9C, 0x22, 0x21,  # STZ $2122   ; byte alto
    0xA9, 0x0F,        # LDA #$0F
    0x8D, 0x00, 0x21,  # STA $2100   ; liga a tela, brilho máximo
    0x80, 0xFE,        # BRA *       ; laço infinito
])
rom[0:len(code)] = code

hdr = 0x7FC0
rom[hdr:hdr + 21] = b"ARKAN TEST ROM".ljust(21)
rom[0x7FD5] = 0x20  # LoROM
rom[0x7FD6] = 0x00  # só ROM
rom[0x7FD7] = 0x05  # 32 KB
rom[0x7FD9] = 0x01  # região
rom[0x7FFC:0x7FFE] = (0x8000).to_bytes(2, "little")  # vetor de RESET

rom[0x7FDC:0x7FE0] = b"\xff\xff\x00\x00"
checksum = sum(rom) & 0xFFFF
rom[0x7FDC:0x7FDE] = (checksum ^ 0xFFFF).to_bytes(2, "little")
rom[0x7FDE:0x7FE0] = checksum.to_bytes(2, "little")

out = sys.argv[1] if len(sys.argv) > 1 else "arkan-test.sfc"
open(out, "wb").write(rom)
print(f"ROM de teste gerada: {out}")
