#include <stdint.h>
#include <stdbool.h>
#include <stdio.h>
typedef void code(void);typedef uint8_t byte;typedef int8_t sbyte;typedef uint16_t ushort;typedef uint32_t uint;typedef uint64_t ulong;
void _nv059885rm(void){}
void _nv059886rm(void){}
void _nv059889rm(void){}
void _nv059890rm(void){}
void _nv059891rm(void){}
void _nv059892rm(void){}
void _nv059893rm(void){}
void _nv059895rm(void){}
void _nv059896rm(void){}
void _nv059897rm(void){}
void _nv059898rm(void){}
void _nv059899rm(void){}
void _nv059900rm(void){}
void _nv059901rm(void){}
void _nv059908rm(void){}
void _nv059909rm(void){}
void _nv059912rm(void){}
void _nv059913rm(void){}
void _nv059915rm(void){}
void _nv059917rm(void){}
void _nv059918rm(void){}
void _nv059919rm(void){}
void _nv059920rm(void){}
void _nv059921rm(void){}
void _nv059922rm(void){}
void _nv059923rm(void){}
void _nv059924rm(void){}
void _nv059925rm(void){}
void _nv059927rm(void){}
void _nv059928rm(void){}
void _nv059929rm(void){}
void _nv059930rm(void){}
void _nv059937rm(void){}
void _nv059938rm(void){}
void _nv059939rm(void){}
void _nv059941rm(void){}
void _nv059942rm(void){}
void _nv059943rm(void){}
void _nv059944rm(void){}
void _nv059945rm(void){}
void _nv059946rm(void){}
void _nv059947rm(void){}
void _nv059948rm(void){}
void _nv059949rm(void){}
void _nv059950rm(void){}
void _nv059952rm(void){}
void _nv059953rm(void){}
void _nv059954rm(void){}
void _nv059955rm(void){}
void _nv059956rm(void){}
void _nv059957rm(void){}
void _nv059958rm(void){}
void _nv059959rm(void){}
void _nv059960rm(void){}
void _nv059961rm(void){}
void _nv059962rm(void){}
void _nv059963rm(void){}
void _nv059964rm(void){}
void _nv059965rm(void){}
void _nv059966rm(void){}
void _nv059970rm(void){}
void _nv059971rm(void){}
void _nv059972rm(void){}
void _nv059973rm(void){}
void _nv059974rm(void){}
void _nv059975rm(void){}
void _nv059978rm(void){}
void _nv059979rm(void){}
void _nv059996rm(void){}
void _nv059997rm(void){}
void _nv060000rm(void){}
void _nv060001rm(void){}
void _nv060002rm(void){}
void _nv060006rm(void){}
void _nv060007rm(void){}
void _nv060043rm(void){}
void _nv060044rm(void){}
void _nv060045rm(void){}
void _nv060046rm(void){}
void _nv060075rm(void){}
void _nv060076rm(void){}
void _nv060077rm(void){}
void _nv060087rm(void){}
void _nv060088rm(void){}
void _nv060108rm(void){}
void _nv060109rm(void){}
void _nv060110rm(void){}
void _nv060111rm(void){}
void _nv060112rm(void){}
void _nv060113rm(void){}
void _nv060114rm(void){}
void _nv060118rm(void){}
void _nv060119rm(void){}
void _nv060123rm(void){}
void _nv060124rm(void){}
void _nv060139rm(void){}
void _nv060140rm(void){}
void _nv060144rm(void){}
void _nv060146rm(void){}
void _nv060147rm(void){}
void _nv060148rm(void){}
void _nv060149rm(void){}
void _nv060150rm(void){}
void _nv060152rm(void){}
void _nv060153rm(void){}
void _nv060154rm(void){}
void _nv060155rm(void){}
void _nv060168rm(void){}
void _nv060169rm(void){}
void _nv060170rm(void){}
void _nv060171rm(void){}
void _nv060173rm(void){}
void _nv060174rm(void){}
void _nv060175rm(void){}
void _nv060176rm(void){}
void _nv060177rm(void){}
void _nv060178rm(void){}
void _nv060182rm(void){}
void _nv060183rm(void){}
void _nv060185rm(void){}
void _nv060186rm(void){}
void _nv060188rm(void){}
void _nv060189rm(void){}
void _nv060190rm(void){}
void _nv060191rm(void){}
void _nv060194rm(void){}
void _nv060195rm(void){}
void _nv060196rm(void){}
void _nv060197rm(void){}
void _nv060201rm(void){}
void _nv060202rm(void){}
void _nv060203rm(void){}
void _nv060210rm(void){}
void _nv060211rm(void){}
/* Inferred Ghidra 12.2 pseudocode; not original source.
 * input_sha256: 5269a23ffba19a17fe16f076463e7ad4151254659441d1711bee6c6221ff6f4b
 * entry: 06cb4a20 name: _nv006018rm
 * per_function_timeout_seconds: 60
 */


void _nv006018rm(long param_1,long param_2)

{
  ushort uVar1;
  ushort uVar2;
  byte bVar3;
  byte bVar4;
  sbyte sVar5;
  uint uVar6;
  uint uVar7;
  uint uVar8;
  code *pcVar9;
  ulong uVar10;
  code *pcVar11;
  bool bVar12;
  
  uVar1 = *(ushort *)(param_2 + 0x10);
  uVar2 = uVar1 >> 5;
  uVar7 = (uint)uVar1;
  bVar3 = (byte)uVar1;
  if (uVar2 == 0) {
    if ((0xff000000UL >> (uVar7 & 0x1f) & 1) == 0) {
      *(code **)(param_1 + 0x100) = _nv059996rm;
      *(code **)(param_1 + 0x108) = _nv060123rm;
    }
    else {
      *(code **)(param_1 + 0x100) = _nv059997rm;
      *(code **)(param_1 + 0x108) = _nv060124rm;
    }
    *(code **)(param_1 + 0x110) = _nv059925rm;
LAB_06cb4a66:
    *(code **)(param_1 + 0x118) = _nv059939rm;
LAB_06cb4a71:
    if (uVar2 == 1) goto LAB_06cb4c85;
LAB_06cb4a7b:
    if (uVar2 != 2) goto LAB_06cb4a85;
    if ((0xc00UL >> (uVar7 & 0x1f) & 1) == 0) {
      if ((0x3e6UL >> (uVar7 & 0x1f) & 1) == 0) goto LAB_06cb4a85;
      goto LAB_06cb567f;
    }
LAB_06cb4c93:
    *(code **)(param_1 + 0x120) = _nv060202rm;
    if (uVar2 != 0) goto LAB_06cb4ca7;
LAB_06cb4a99:
    uVar6 = uVar7 & 0x1f;
    if ((0xff000000UL >> uVar6 & 1) == 0) {
      *(code **)(param_1 + 0x128) = _nv060170rm;
      *(code **)(param_1 + 0x130) = _nv060113rm;
      if ((0x3000000UL >> uVar6 & 1) != 0) goto LAB_06cb4ad2;
LAB_06cb51d5:
      uVar10 = 0xfc000000L >> (uVar7 & 0x1f);
joined_r0x06cb51e3:
      if ((uVar10 & 1) == 0) goto LAB_06cb51e9;
      *(code **)(param_1 + 0x138) = _nv060150rm;
      goto joined_r0x06cb55db;
    }
    *(code **)(param_1 + 0x128) = _nv060171rm;
    *(code **)(param_1 + 0x130) = _nv060112rm;
    if ((0x3000000UL >> uVar6 & 1) == 0) goto LAB_06cb51d5;
LAB_06cb4ad2:
    *(code **)(param_1 + 0x138) = _nv060149rm;
LAB_06cb4add:
    *(code **)(param_1 + 0x140) = _nv060183rm;
    *(code **)(param_1 + 0x148) = _nv059915rm;
    if (uVar2 != 2) {
      *(code **)(param_1 + 0x150) = _nv060153rm;
      if (uVar2 != 0) {
        if (uVar2 != 1) goto LAB_06cb526a;
        goto LAB_06cb5839;
      }
      uVar6 = uVar1 & 0x1f;
      pcVar9 = _nv059972rm;
      if ((0xff000000UL >> (sbyte)uVar6 & 1) != 0) {
        pcVar9 = _nv059974rm;
      }
      *(code **)(param_1 + 0x158) = pcVar9;
      if ((0x1f000000UL >> uVar6 & 1) == 0) goto LAB_06cb4b49;
LAB_06cb5292:
      *(code **)(param_1 + 0x160) = _nv060176rm;
      *(code **)(param_1 + 0x168) = _nv060194rm;
      if (uVar6 == 0x1d) goto LAB_06cb52b1;
      goto LAB_06cb5c60;
    }
LAB_06cb524b:
    if ((0xc00UL >> (uVar7 & 0x1f) & 1) == 0) {
      *(code **)(param_1 + 0x150) = _nv060153rm;
    }
    else {
LAB_06cb56c3:
      *(code **)(param_1 + 0x150) = _nv060154rm;
    }
LAB_06cb526a:
    *(code **)(param_1 + 0x158) = _nv059972rm;
    uVar6 = uVar7 & 0x1f;
    if (uVar2 == 0) {
      if ((0x1f000000UL >> uVar6 & 1) != 0) goto LAB_06cb5292;
LAB_06cb4b49:
      uVar10 = 0xe0000000L >> (uVar1 & 0x1f);
      goto joined_r0x06cb4b57;
    }
    if ((uVar2 == 2) && ((0xc00UL >> uVar6 & 1) != 0)) {
      *(code **)(param_1 + 0x160) = _nv060175rm;
      goto LAB_06cb4da5;
    }
LAB_06cb4b5d:
    *(code **)(param_1 + 0x160) = _nv060178rm;
    if (uVar2 == 0) goto LAB_06cb4b71;
LAB_06cb4dae:
    *(code **)(param_1 + 0x168) = _nv060195rm;
    if (uVar2 == 2) {
      if ((0x3e0UL >> (uVar7 & 0x1f) & 1) == 0) {
        if ((6UL >> (uVar7 & 0x1f) & 1) == 0) goto LAB_06cb5f1f;
LAB_06cb5cce:
        pcVar9 = _nv060046rm;
LAB_06cb5cd5:
        *(code **)(param_1 + 0x170) = pcVar9;
      }
      else {
        *(code **)(param_1 + 0x170) = _nv060044rm;
      }
    }
    else {
      if (uVar2 == 1) {
        if ((0x79f8ffe8UL >> (uVar7 & 0x1f) & 1) != 0) goto LAB_06cb5cce;
LAB_06cb5f1f:
        pcVar9 = _nv060043rm;
        goto LAB_06cb5cd5;
      }
      *(code **)(param_1 + 0x170) = _nv060043rm;
    }
    *(code **)(param_1 + 0x178) = _nv060168rm;
    *(code **)(param_1 + 0x180) = _nv060146rm;
    if (uVar2 != 1) {
      *(code **)(param_1 + 0x188) = _nv059895rm;
      *(code **)(param_1 + 400) = _nv060140rm;
      *(code **)(param_1 + 0x198) = _nv059890rm;
      if (uVar2 == 0) {
LAB_06cb59e7:
        if ((0x3000000UL >> (uVar7 & 0x1f) & 1) != 0) goto LAB_06cb5330;
      }
      else {
LAB_06cb5f5a:
        if (uVar2 == 2) {
          if ((0xfe6UL >> (uVar7 & 0x1f) & 1) != 0) goto LAB_06cb5330;
          pcVar9 = _nv060110rm;
          goto LAB_06cb5337;
        }
      }
      *(code **)(param_1 + 0x1a0) = _nv060110rm;
      goto LAB_06cb533e;
    }
    pcVar9 = _nv059895rm;
    sVar5 = (sbyte)(uVar7 & 0x1f);
    uVar10 = 7L >> sVar5;
    if ((uVar10 & 1) != 0) {
      pcVar9 = _nv059893rm;
    }
    *(code **)(param_1 + 0x188) = pcVar9;
    pcVar9 = _nv060140rm;
    if ((0x7efUL >> sVar5 & 1) != 0) {
      pcVar9 = _nv060139rm;
    }
    *(code **)(param_1 + 400) = pcVar9;
    if ((0x7e8UL >> (uVar7 & 0x1f) & 1) == 0) {
      if ((uVar10 & 1) == 0) {
LAB_06cb59d3:
        *(code **)(param_1 + 0x198) = _nv059890rm;
        if (uVar2 == 0) goto LAB_06cb59e7;
        if (uVar2 != 1) goto LAB_06cb5f5a;
      }
      else {
        *(code **)(param_1 + 0x198) = _nv059889rm;
      }
    }
    else {
      *(code **)(param_1 + 0x198) = _nv059891rm;
    }
    uVar6 = uVar7 & 0x1f;
    pcVar9 = _nv060110rm;
    if ((0xf0000000UL >> (sbyte)uVar6 & 1) != 0) {
      pcVar9 = _nv060111rm;
    }
    *(code **)(param_1 + 0x1a0) = pcVar9;
    if ((0x9f8ffe8UL >> uVar6 & 1) == 0) {
      *(code **)(param_1 + 0x1a8) = _nv060197rm;
      *(code **)(param_1 + 0x1b0) = _nv060186rm;
      uVar10 = 7L >> uVar6;
      *(code **)(param_1 + 0x1b8) = _nv059913rm;
      *(code **)(param_1 + 0x1c0) = _nv059964rm;
      *(code **)(param_1 + 0x1c8) = _nv059966rm;
      goto joined_r0x06cb4edf;
    }
    *(code **)(param_1 + 0x1a8) = _nv060196rm;
    *(code **)(param_1 + 0x1b0) = _nv060185rm;
    *(code **)(param_1 + 0x1b8) = _nv059912rm;
    *(code **)(param_1 + 0x1c0) = _nv059963rm;
    *(code **)(param_1 + 0x1c8) = _nv059965rm;
    *(code **)(param_1 + 0x1d0) = _nv059943rm;
LAB_06cb4efd:
    uVar10 = 0x60000000L >> (bVar3 & 0x1f);
    uVar6 = (uint)uVar10;
    if ((uVar10 & 1) == 0) {
      *(code **)(param_1 + 0x1d8) = _nv059958rm;
      pcVar9 = _nv059956rm;
    }
    else {
      *(code **)(param_1 + 0x1d8) = _nv059959rm;
      pcVar9 = _nv059957rm;
    }
    *(code **)(param_1 + 0x1e0) = pcVar9;
LAB_06cb4f33:
    if ((uVar6 & 1) == 0) {
      *(code **)(param_1 + 0x1e8) = _nv059948rm;
      bVar12 = (0x60000000UL >> (bVar3 & 0x1f) & 1) != 0;
      pcVar9 = _nv059955rm;
      if (!bVar12) {
        pcVar9 = _nv059954rm;
      }
      *(code **)(param_1 + 0x1f0) = pcVar9;
      if (bVar12) goto LAB_06cb4f52;
      *(code **)(param_1 + 0x1f8) = _nv059962rm;
      *(code **)(param_1 + 0x200) = _nv059946rm;
      *(code **)(param_1 + 0x208) = _nv059945rm;
      *(code **)(param_1 + 0x210) = _nv059953rm;
    }
    else {
      *(code **)(param_1 + 0x1e8) = _nv059950rm;
      *(code **)(param_1 + 0x1f0) = _nv059955rm;
LAB_06cb4f52:
      *(code **)(param_1 + 0x1f8) = _nv059961rm;
      *(code **)(param_1 + 0x200) = _nv059947rm;
      *(code **)(param_1 + 0x208) = _nv059944rm;
      *(code **)(param_1 + 0x210) = _nv059952rm;
    }
LAB_06cb4f7e:
    if ((0xfUL >> (uVar7 & 0x1f) & 1) != 0) {
      *(code **)(param_1 + 0x218) = _nv059929rm;
      *(code **)(param_1 + 0x220) = _nv059928rm;
      if ((7UL >> (uVar7 & 0x1f) & 1) == 0) {
LAB_06cb5b80:
        *(code **)(param_1 + 0x228) = _nv060000rm;
        if (uVar2 == 0) goto joined_r0x06cb615e;
        if (uVar2 != 1) goto LAB_06cb5947;
        goto LAB_06cb5b9e;
      }
LAB_06cb4fb2:
      *(code **)(param_1 + 0x228) = _nv060002rm;
      pcVar9 = _nv059978rm;
      goto LAB_06cb4fc4;
    }
LAB_06cb5913:
    *(code **)(param_1 + 0x218) = _nv059930rm;
    if (uVar2 == 0) {
LAB_06cb5c23:
      if ((0xff000000UL >> (uVar7 & 0x1f) & 1) != 0) goto LAB_06cb544d;
      *(code **)(param_1 + 0x220) = _nv059927rm;
LAB_06cb5458:
      if ((0x3000000UL >> (uVar7 & 0x1f) & 1) == 0) {
        if ((0xfc000000UL >> (uVar7 & 0x1f) & 1) == 0) goto LAB_06cb5b80;
        *(code **)(param_1 + 0x228) = _nv060002rm;
      }
      else {
        *(code **)(param_1 + 0x228) = _nv060001rm;
      }
joined_r0x06cb615e:
      if ((0xff000000UL >> (uVar7 & 0x1f) & 1) == 0) {
        *(code **)(param_1 + 0x230) = _nv059979rm;
        *(code **)(param_1 + 0x238) = _nv060174rm;
        if ((0xff000000UL >> (uVar7 & 0x1f) & 1) != 0) goto LAB_06cb5497;
        *(code **)(param_1 + 0x240) = _nv060211rm;
        if ((uVar7 & 0x1f) == 0x1f) goto LAB_06cb5bd0;
        *(code **)(param_1 + 0x248) = _nv060108rm;
        goto LAB_06cb54bf;
      }
      *(code **)(param_1 + 0x230) = _nv059978rm;
      *(code **)(param_1 + 0x238) = _nv060173rm;
LAB_06cb5497:
      *(code **)(param_1 + 0x240) = _nv060210rm;
      if ((uVar7 & 0x1f) != 0x1f) goto LAB_06cb54ab;
LAB_06cb5bd0:
      *(code **)(param_1 + 0x248) = _nv060109rm;
LAB_06cb5bdb:
      *(code **)(param_1 + 0x250) = _nv060189rm;
      *(code **)(param_1 + 600) = _nv059970rm;
      if ((0xff000000UL >> (uVar7 & 0x1f) & 1) == 0) {
LAB_06cb5c00:
        *(code **)(param_1 + 0x260) = _nv059886rm;
      }
      else {
LAB_06cb54f2:
        *(code **)(param_1 + 0x260) = _nv059885rm;
      }
      if ((0x1f000000UL >> (uVar7 & 0x1f) & 1) == 0) goto LAB_06cb5750;
      *(code **)(param_1 + 0x268) = _nv059921rm;
      *(code **)(param_1 + 0x270) = _nv059896rm;
      goto LAB_06cb5522;
    }
    if (uVar2 == 1) goto LAB_06cb5e17;
LAB_06cb5931:
    *(code **)(param_1 + 0x220) = _nv059927rm;
    *(code **)(param_1 + 0x228) = _nv060000rm;
LAB_06cb5947:
    *(code **)(param_1 + 0x230) = _nv059979rm;
    *(code **)(param_1 + 0x238) = _nv060174rm;
    *(code **)(param_1 + 0x240) = _nv060211rm;
    *(code **)(param_1 + 0x248) = _nv060108rm;
LAB_06cb5973:
    *(code **)(param_1 + 0x250) = _nv060188rm;
    *(code **)(param_1 + 600) = _nv059971rm;
    *(code **)(param_1 + 0x260) = _nv059886rm;
    if (uVar2 == 2) {
      if ((0xfe6UL >> (uVar7 & 0x1f) & 1) == 0) goto LAB_06cb5750;
      *(code **)(param_1 + 0x268) = _nv059922rm;
      goto LAB_06cb576f;
    }
    *(code **)(param_1 + 0x268) = _nv059923rm;
    *(code **)(param_1 + 0x270) = _nv059896rm;
    if (uVar2 != 1) goto LAB_06cb5522;
    uVar6 = uVar7 & 0x1f;
    uVar10 = 0xf9f00000L >> (sbyte)uVar6;
    uVar8 = (uint)uVar10;
    if ((uVar10 & 1) == 0) goto LAB_06cb5ae3;
LAB_06cb506d:
    *(code **)(param_1 + 0x278) = _nv059901rm;
    uVar8 = 1;
LAB_06cb507d:
    pcVar9 = _nv060190rm;
    if (uVar6 == 0xf) {
      pcVar9 = _nv060191rm;
    }
    *(code **)(param_1 + 0x280) = pcVar9;
    if ((0xf0000000UL >> uVar6 & 1) == 0) {
      *(code **)(param_1 + 0x288) = _nv059908rm;
      if ((0x9f8ffe8UL >> uVar6 & 1) == 0) {
        *(code **)(param_1 + 0x290) = _nv059918rm;
LAB_06cb5a8e:
        uVar6 = uVar7 & 0x1f;
        if ((0xf9f00000UL >> uVar6 & 1) == 0) goto LAB_06cb6110;
        *(code **)(param_1 + 0x298) = _nv060119rm;
      }
      else {
        *(code **)(param_1 + 0x290) = _nv059920rm;
        if (uVar8 != 0) goto LAB_06cb6100;
        *(code **)(param_1 + 0x298) = _nv060118rm;
      }
LAB_06cb50e6:
      uVar6 = uVar7 & 0x1f;
    }
    else {
      *(code **)(param_1 + 0x288) = _nv059909rm;
      if ((0x9f8ffe8UL >> uVar6 & 1) == 0) {
        *(code **)(param_1 + 0x290) = _nv059919rm;
        if (uVar8 != 0) {
          pcVar9 = _nv060119rm;
          goto LAB_06cb50df;
        }
LAB_06cb6110:
        *(code **)(param_1 + 0x298) = _nv060118rm;
      }
      else {
        *(code **)(param_1 + 0x290) = _nv059920rm;
        if (uVar8 == 0) {
          pcVar9 = _nv060118rm;
LAB_06cb50df:
          *(code **)(param_1 + 0x298) = pcVar9;
          goto LAB_06cb50e6;
        }
LAB_06cb6100:
        *(code **)(param_1 + 0x298) = _nv060119rm;
      }
    }
    if ((0xe0000000UL >> uVar6 & 1) == 0) {
LAB_06cb5a10:
      *(code **)(param_1 + 0x2a0) = _nv060006rm;
      if (uVar2 == 2) {
        if ((0x3e0UL >> (uVar7 & 0x1f) & 1) == 0) {
          if ((6UL >> (uVar7 & 0x1f) & 1) == 0) {
            *(code **)(param_1 + 0x2a8) = _nv060075rm;
          }
          else {
LAB_06cb5b69:
            *(code **)(param_1 + 0x2a8) = _nv060076rm;
          }
        }
        else {
LAB_06cb5a39:
          *(code **)(param_1 + 0x2a8) = _nv060077rm;
        }
        if ((0xc00UL >> (uVar7 & 0x1f) & 1) != 0) {
          *(code **)(param_1 + 0x2b0) = _nv060088rm;
          return;
        }
        goto LAB_06cb5586;
      }
      if (uVar2 != 1) goto LAB_06cb557b;
      uVar6 = uVar7 & 0x1f;
    }
    else {
      *(code **)(param_1 + 0x2a0) = _nv060007rm;
    }
    if ((0x60000000UL >> uVar6 & 1) != 0) {
      *(code **)(param_1 + 0x2a8) = _nv060076rm;
      goto LAB_06cb5586;
    }
  }
  else {
    if (uVar2 != 1) {
      *(code **)(param_1 + 0x100) = _nv059996rm;
      *(code **)(param_1 + 0x108) = _nv060123rm;
      *(code **)(param_1 + 0x110) = _nv059925rm;
      if (uVar2 == 2) {
        if ((0xc00UL >> (uVar7 & 0x1f) & 1) != 0) goto LAB_06cb4c70;
        if ((0x3e6UL >> (uVar7 & 0x1f) & 1) != 0) goto LAB_06cb5196;
      }
      goto LAB_06cb4a66;
    }
    uVar6 = uVar1 & 0x1f;
    if ((0xfUL >> uVar6 & 1) == 0) {
      *(code **)(param_1 + 0x100) = _nv059996rm;
      *(code **)(param_1 + 0x108) = _nv060123rm;
    }
    else {
      *(code **)(param_1 + 0x100) = _nv059997rm;
      *(code **)(param_1 + 0x108) = _nv060124rm;
    }
    if (uVar6 != 0x1f) {
      *(code **)(param_1 + 0x110) = _nv059925rm;
      if ((0x70000000UL >> uVar6 & 1) == 0) goto LAB_06cb4a66;
LAB_06cb5196:
      *(code **)(param_1 + 0x118) = _nv059938rm;
      goto LAB_06cb4a71;
    }
    *(code **)(param_1 + 0x110) = _nv059924rm;
LAB_06cb4c70:
    *(code **)(param_1 + 0x118) = _nv059937rm;
    if (uVar2 != 1) goto LAB_06cb4a7b;
LAB_06cb4c85:
    if ((uVar7 & 0x1f) == 0x1f) goto LAB_06cb4c93;
    if ((0x70000000UL >> (uVar7 & 0x1f) & 1) == 0) {
LAB_06cb4a85:
      *(code **)(param_1 + 0x120) = _nv060201rm;
    }
    else {
LAB_06cb567f:
      *(code **)(param_1 + 0x120) = _nv060203rm;
    }
    if (uVar2 == 0) goto LAB_06cb4a99;
LAB_06cb4ca7:
    if (uVar2 == 1) {
      uVar6 = uVar7 & 0x1f;
      pcVar9 = _nv060171rm;
      if ((0xfUL >> (sbyte)uVar6 & 1) == 0) {
        pcVar9 = _nv060170rm;
      }
      *(code **)(param_1 + 0x128) = pcVar9;
      if ((0x9f8ffe8UL >> uVar6 & 1) == 0) {
        pcVar9 = _nv060112rm;
        if ((7UL >> (sbyte)uVar6 & 1) == 0) {
          pcVar9 = _nv060113rm;
        }
        *(code **)(param_1 + 0x130) = pcVar9;
      }
      else {
        *(code **)(param_1 + 0x130) = _nv060114rm;
      }
      if (uVar6 == 0x1f) {
LAB_06cb55cc:
        *(code **)(param_1 + 0x138) = _nv060147rm;
        goto joined_r0x06cb55db;
      }
      if ((0x19f8ffe8UL >> uVar6 & 1) == 0) {
        uVar10 = 7L >> uVar6;
        goto joined_r0x06cb51e3;
      }
      *(code **)(param_1 + 0x138) = _nv060152rm;
      if ((0x60000000UL >> uVar6 & 1) == 0) goto LAB_06cb4d3f;
LAB_06cb55f5:
      *(code **)(param_1 + 0x140) = _nv060182rm;
      if ((uVar7 & 0x1f) != 0x1f) goto LAB_06cb5609;
LAB_06cb4d53:
      *(code **)(param_1 + 0x148) = _nv059917rm;
LAB_06cb4d5e:
      *(code **)(param_1 + 0x150) = _nv060155rm;
      if ((uVar7 & 0x1f) != 0x1c) goto LAB_06cb5636;
LAB_06cb4d72:
      *(code **)(param_1 + 0x158) = _nv059973rm;
    }
    else {
      *(code **)(param_1 + 0x128) = _nv060170rm;
      *(code **)(param_1 + 0x130) = _nv060113rm;
      if (uVar2 == 2) {
        if ((0xc00UL >> (uVar7 & 0x1f) & 1) != 0) goto LAB_06cb55cc;
      }
      else if (uVar2 == 0) goto LAB_06cb51d5;
LAB_06cb51e9:
      *(code **)(param_1 + 0x138) = _nv060148rm;
joined_r0x06cb55db:
      if (uVar2 != 1) {
        if (uVar2 != 2) goto LAB_06cb4add;
        pcVar9 = _nv060183rm;
        if ((0x3e6UL >> (sbyte)(uVar7 & 0x1f) & 1) != 0) {
          pcVar9 = _nv060182rm;
        }
        *(code **)(param_1 + 0x140) = pcVar9;
        if ((0xc00UL >> (uVar7 & 0x1f) & 1) == 0) {
          *(code **)(param_1 + 0x148) = _nv059915rm;
          goto LAB_06cb524b;
        }
        *(code **)(param_1 + 0x148) = _nv059917rm;
        goto LAB_06cb56c3;
      }
      if ((0x60000000UL >> (uVar7 & 0x1f) & 1) != 0) goto LAB_06cb55f5;
LAB_06cb4d3f:
      *(code **)(param_1 + 0x140) = _nv060183rm;
      if ((uVar7 & 0x1f) == 0x1f) goto LAB_06cb4d53;
LAB_06cb5609:
      *(code **)(param_1 + 0x148) = _nv059915rm;
      if ((uVar7 & 0x1f) == 0x1f) goto LAB_06cb4d5e;
      *(code **)(param_1 + 0x150) = _nv060153rm;
      if ((uVar7 & 0x1f) == 0x1c) goto LAB_06cb4d72;
LAB_06cb5636:
      if ((0x9f8ffe8UL >> (uVar7 & 0x1f) & 1) == 0) {
LAB_06cb5839:
        pcVar9 = _nv059972rm;
        if ((7UL >> (bVar3 & 0x1f) & 1) != 0) {
          pcVar9 = _nv059974rm;
        }
        *(code **)(param_1 + 0x158) = pcVar9;
      }
      else {
        *(code **)(param_1 + 0x158) = _nv059975rm;
      }
    }
    if ((uVar7 & 0x1f) == 0x1f) {
      *(code **)(param_1 + 0x160) = _nv060175rm;
    }
    else {
      uVar10 = 7L >> (uVar7 & 0x1f);
joined_r0x06cb4b57:
      if ((uVar10 & 1) == 0) goto LAB_06cb4b5d;
      *(code **)(param_1 + 0x160) = _nv060177rm;
    }
LAB_06cb4da5:
    if (uVar2 != 0) goto LAB_06cb4dae;
LAB_06cb4b71:
    uVar6 = uVar1 & 0x1f;
    if ((0x1f000000UL >> uVar6 & 1) == 0) {
      *(code **)(param_1 + 0x168) = _nv060195rm;
      if (uVar6 == 0x1d) {
        *(code **)(param_1 + 0x170) = _nv060045rm;
        *(code **)(param_1 + 0x178) = _nv060168rm;
        goto LAB_06cb4baf;
      }
LAB_06cb5c60:
      *(code **)(param_1 + 0x170) = _nv060043rm;
      uVar6 = uVar7 & 0x1f;
      if ((0x1f000000UL >> uVar6 & 1) == 0) goto LAB_06cb5c7f;
LAB_06cb52cb:
      sVar5 = (sbyte)uVar6;
      *(code **)(param_1 + 0x178) = _nv060169rm;
      if ((0x3000000UL >> uVar6 & 1) != 0) goto LAB_06cb52e5;
LAB_06cb4bbe:
      *(code **)(param_1 + 0x180) = _nv060146rm;
      pcVar9 = _nv059895rm;
      if ((0xfc000000UL >> (sbyte)uVar6 & 1) != 0) {
        pcVar9 = _nv059893rm;
      }
      *(code **)(param_1 + 0x188) = pcVar9;
      if ((0xff000000UL >> uVar6 & 1) == 0) {
        *(code **)(param_1 + 400) = _nv060140rm;
        goto LAB_06cb59d3;
      }
      *(code **)(param_1 + 400) = _nv060139rm;
      *(code **)(param_1 + 0x198) = _nv059889rm;
      *(code **)(param_1 + 0x1a0) = _nv060110rm;
    }
    else {
      *(code **)(param_1 + 0x168) = _nv060194rm;
      if (uVar6 != 0x1d) goto LAB_06cb5c60;
LAB_06cb52b1:
      *(code **)(param_1 + 0x170) = _nv060045rm;
      if ((0x1f000000UL >> uVar6 & 1) != 0) goto LAB_06cb52cb;
LAB_06cb5c7f:
      *(code **)(param_1 + 0x178) = _nv060168rm;
LAB_06cb4baf:
      sVar5 = (sbyte)uVar6;
      if ((0x3000000UL >> uVar6 & 1) == 0) goto LAB_06cb4bbe;
LAB_06cb52e5:
      *(code **)(param_1 + 0x180) = _nv060144rm;
      *(code **)(param_1 + 0x188) = _nv059892rm;
      pcVar9 = _nv060140rm;
      bVar12 = (0xff000000UL >> sVar5 & 1) == 0;
      if (!bVar12) {
        pcVar9 = _nv060139rm;
      }
      *(code **)(param_1 + 400) = pcVar9;
      if (bVar12) goto LAB_06cb59d3;
      *(code **)(param_1 + 0x198) = _nv059889rm;
LAB_06cb5330:
      pcVar9 = _nv060111rm;
LAB_06cb5337:
      *(code **)(param_1 + 0x1a0) = pcVar9;
    }
LAB_06cb533e:
    *(code **)(param_1 + 0x1a8) = _nv060197rm;
    *(code **)(param_1 + 0x1b0) = _nv060186rm;
    *(code **)(param_1 + 0x1b8) = _nv059913rm;
    *(code **)(param_1 + 0x1c0) = _nv059964rm;
    *(code **)(param_1 + 0x1c8) = _nv059966rm;
    if (uVar2 == 0) {
      uVar10 = 0xff000000L >> (uVar7 & 0x1f);
joined_r0x06cb4edf:
      if ((uVar10 & 1) == 0) {
        *(code **)(param_1 + 0x1d0) = _nv059942rm;
      }
      else {
        *(code **)(param_1 + 0x1d0) = _nv059941rm;
      }
      if (uVar2 == 1) goto LAB_06cb4efd;
      bVar4 = bVar3 & 0x1f;
      if (uVar2 != 2) goto LAB_06cb53b9;
LAB_06cb5d18:
      pcVar11 = _nv059956rm;
      pcVar9 = _nv059958rm;
      if ((0x3e6UL >> bVar4 & 1) != 0) {
        pcVar9 = _nv059959rm;
      }
      *(code **)(param_1 + 0x1d8) = pcVar9;
      sVar5 = (sbyte)(uVar7 & 0x1f);
      uVar10 = 0xfe6L >> sVar5;
      uVar6 = (uint)uVar10;
      if ((uVar10 & 1) != 0) {
        pcVar11 = _nv059957rm;
      }
      *(code **)(param_1 + 0x1e0) = pcVar11;
      if ((0xc00UL >> (uVar7 & 0x1f) & 1) != 0) goto LAB_06cb58c8;
      pcVar9 = _nv059950rm;
      if ((0x3e6UL >> sVar5 & 1) == 0) {
        pcVar9 = _nv059948rm;
      }
      *(code **)(param_1 + 0x1e8) = pcVar9;
LAB_06cb5d9e:
      if ((0xfe6UL >> (bVar3 & 0x1f) & 1) == 0) goto LAB_06cb5db7;
LAB_06cb58dc:
      *(code **)(param_1 + 0x1f0) = _nv059955rm;
      *(code **)(param_1 + 0x1f8) = _nv059961rm;
LAB_06cb58f2:
      *(code **)(param_1 + 0x200) = _nv059947rm;
      *(code **)(param_1 + 0x208) = _nv059944rm;
      *(code **)(param_1 + 0x210) = _nv059952rm;
      goto LAB_06cb5913;
    }
    *(code **)(param_1 + 0x1d0) = _nv059942rm;
    if (uVar2 != 2) {
      if (uVar2 == 1) goto LAB_06cb4efd;
LAB_06cb53b9:
      *(code **)(param_1 + 0x1d8) = _nv059958rm;
      *(code **)(param_1 + 0x1e0) = _nv059956rm;
      if (uVar2 == 1) {
        uVar6 = (uint)(0x60000000L >> (bVar3 & 0x1f));
        goto LAB_06cb4f33;
      }
      *(code **)(param_1 + 0x1e8) = _nv059948rm;
      if (uVar2 == 2) goto LAB_06cb5d9e;
      *(code **)(param_1 + 0x1f0) = _nv059954rm;
      *(code **)(param_1 + 0x1f8) = _nv059962rm;
      *(code **)(param_1 + 0x200) = _nv059946rm;
      *(code **)(param_1 + 0x208) = _nv059945rm;
      *(code **)(param_1 + 0x210) = _nv059953rm;
      if (uVar2 != 0) {
        if (uVar2 != 1) goto LAB_06cb5e02;
        goto LAB_06cb4f7e;
      }
      if ((0xff000000UL >> (uVar7 & 0x1f) & 1) == 0) {
        *(code **)(param_1 + 0x218) = _nv059930rm;
        goto LAB_06cb5c23;
      }
      *(code **)(param_1 + 0x218) = _nv059929rm;
LAB_06cb544d:
      *(code **)(param_1 + 0x220) = _nv059928rm;
      goto LAB_06cb5458;
    }
    bVar4 = (byte)(uVar7 & 0x1f);
    if ((0xc00UL >> (uVar7 & 0x1f) & 1) == 0) goto LAB_06cb5d18;
    *(code **)(param_1 + 0x1d8) = _nv059960rm;
    pcVar9 = _nv059957rm;
    uVar6 = (uint)(0xfe6UL >> bVar4);
    if ((0xfe6UL >> bVar4 & 1) == 0) {
      pcVar9 = _nv059956rm;
    }
    *(code **)(param_1 + 0x1e0) = pcVar9;
LAB_06cb58c8:
    *(code **)(param_1 + 0x1e8) = _nv059949rm;
    if ((uVar6 & 1) != 0) goto LAB_06cb58dc;
LAB_06cb5db7:
    *(code **)(param_1 + 0x1f0) = _nv059954rm;
    *(code **)(param_1 + 0x1f8) = _nv059962rm;
    if ((0xfe6UL >> (uVar7 & 0x1f) & 1) != 0) goto LAB_06cb58f2;
    *(code **)(param_1 + 0x200) = _nv059946rm;
    *(code **)(param_1 + 0x208) = _nv059945rm;
    *(code **)(param_1 + 0x210) = _nv059953rm;
LAB_06cb5e02:
    *(code **)(param_1 + 0x218) = _nv059930rm;
    if (uVar2 != 1) goto LAB_06cb5931;
LAB_06cb5e17:
    if ((0xfUL >> (uVar7 & 0x1f) & 1) == 0) {
      *(code **)(param_1 + 0x220) = _nv059927rm;
    }
    else {
      *(code **)(param_1 + 0x220) = _nv059928rm;
    }
    if ((7UL >> (uVar7 & 0x1f) & 1) != 0) goto LAB_06cb4fb2;
    *(code **)(param_1 + 0x228) = _nv060000rm;
LAB_06cb5b9e:
    pcVar9 = _nv059979rm;
    if ((7UL >> (bVar3 & 0x1f) & 1) != 0) {
      pcVar9 = _nv059978rm;
    }
LAB_06cb4fc4:
    *(code **)(param_1 + 0x230) = pcVar9;
    if ((0xfUL >> (uVar7 & 0x1f) & 1) == 0) {
      *(code **)(param_1 + 0x238) = _nv060174rm;
      if ((0xfUL >> (uVar7 & 0x1f) & 1) == 0) {
        *(code **)(param_1 + 0x240) = _nv060211rm;
      }
      else {
        *(code **)(param_1 + 0x240) = _nv060210rm;
      }
      if ((uVar1 & 0x1f) != 0) {
        *(code **)(param_1 + 0x248) = _nv060108rm;
        goto LAB_06cb6070;
      }
LAB_06cb4ffa:
      *(code **)(param_1 + 0x248) = _nv060109rm;
LAB_06cb5005:
      *(code **)(param_1 + 0x250) = _nv060189rm;
      uVar6 = 0;
      *(code **)(param_1 + 600) = _nv059970rm;
LAB_06cb501d:
      *(code **)(param_1 + 0x260) = _nv059885rm;
    }
    else {
      *(code **)(param_1 + 0x238) = _nv060173rm;
      *(code **)(param_1 + 0x240) = _nv060210rm;
      if ((uVar1 & 0x1f) == 0) goto LAB_06cb4ffa;
LAB_06cb54ab:
      *(code **)(param_1 + 0x248) = _nv060108rm;
      if (uVar2 == 0) {
LAB_06cb54bf:
        if ((uVar7 & 0x1f) == 0x1f) goto LAB_06cb5bdb;
        *(code **)(param_1 + 0x250) = _nv060188rm;
        *(code **)(param_1 + 600) = _nv059971rm;
        if ((0xff000000UL >> (uVar7 & 0x1f) & 1) == 0) goto LAB_06cb5c00;
        goto LAB_06cb54f2;
      }
      if (uVar2 != 1) goto LAB_06cb5973;
LAB_06cb6070:
      if ((uVar1 & 0x1f) == 0) goto LAB_06cb5005;
      uVar6 = (uint)(uVar1 & 0x1f);
      *(code **)(param_1 + 0x250) = _nv060188rm;
      *(code **)(param_1 + 600) = _nv059971rm;
      if ((7UL >> uVar6 & 1) != 0) goto LAB_06cb501d;
      *(code **)(param_1 + 0x260) = _nv059886rm;
    }
    if ((0xf0000000UL >> uVar6 & 1) != 0) {
      *(code **)(param_1 + 0x268) = _nv059922rm;
LAB_06cb5042:
      sVar5 = (sbyte)uVar6;
      if ((0xf800UL >> uVar6 & 1) == 0) {
        if ((0x9f00000UL >> uVar6 & 1) == 0) {
          pcVar9 = _nv059896rm;
          if ((0x70000000UL >> sVar5 & 1) != 0) {
            pcVar9 = _nv059899rm;
          }
          *(code **)(param_1 + 0x270) = pcVar9;
          goto LAB_06cb505c;
        }
        *(code **)(param_1 + 0x270) = _nv059897rm;
        uVar8 = (uint)(0xf9f00000L >> sVar5);
      }
      else {
        *(code **)(param_1 + 0x270) = _nv059898rm;
LAB_06cb505c:
        uVar8 = (uint)(0xf9f00000L >> sVar5);
      }
      if ((0xf9f00000UL >> sVar5 & 1) != 0) goto LAB_06cb506d;
LAB_06cb5ae3:
      uVar8 = uVar8 & 1;
      *(code **)(param_1 + 0x278) = _nv059900rm;
      goto LAB_06cb507d;
    }
LAB_06cb5750:
    *(code **)(param_1 + 0x268) = _nv059923rm;
    if (uVar2 == 1) {
      uVar6 = uVar7 & 0x1f;
      goto LAB_06cb5042;
    }
    if (uVar2 == 2) {
LAB_06cb576f:
      pcVar9 = _nv059896rm;
      if ((0x3e6UL >> (sbyte)(uVar7 & 0x1f) & 1) != 0) {
        pcVar9 = _nv059899rm;
      }
      *(code **)(param_1 + 0x270) = pcVar9;
      pcVar9 = _nv059901rm;
      if ((0xfe6UL >> (uVar7 & 0x1f) & 1) == 0) goto LAB_06cb5522;
    }
    else {
      *(code **)(param_1 + 0x270) = _nv059896rm;
LAB_06cb5522:
      pcVar9 = _nv059900rm;
    }
    *(code **)(param_1 + 0x278) = pcVar9;
    *(code **)(param_1 + 0x280) = _nv060190rm;
    if (uVar2 == 2) {
      uVar6 = uVar7 & 0x1f;
      bVar12 = (0xfe6UL >> (sbyte)uVar6 & 1) == 0;
      pcVar9 = _nv059909rm;
      if (bVar12) {
        pcVar9 = _nv059908rm;
      }
      *(code **)(param_1 + 0x288) = pcVar9;
      if (bVar12) {
        *(code **)(param_1 + 0x290) = _nv059918rm;
        pcVar9 = _nv060118rm;
      }
      else {
        *(code **)(param_1 + 0x290) = _nv059919rm;
        pcVar9 = _nv060119rm;
      }
      *(code **)(param_1 + 0x298) = pcVar9;
      if ((6UL >> uVar6 & 1) == 0) goto LAB_06cb5a10;
      *(code **)(param_1 + 0x2a0) = _nv060007rm;
      if ((0x3e0UL >> uVar6 & 1) == 0) goto LAB_06cb5b69;
      goto LAB_06cb5a39;
    }
    *(code **)(param_1 + 0x288) = _nv059908rm;
    *(code **)(param_1 + 0x290) = _nv059918rm;
    if (uVar2 == 1) goto LAB_06cb5a8e;
    *(code **)(param_1 + 0x298) = _nv060118rm;
    *(code **)(param_1 + 0x2a0) = _nv060006rm;
  }
LAB_06cb557b:
  *(code **)(param_1 + 0x2a8) = _nv060075rm;
LAB_06cb5586:
  *(code **)(param_1 + 0x2b0) = _nv060087rm;
  return;
}


int main(){unsigned char b[0x1000]={0},h[0x100]={0};*(ushort*)(h+0x10)=0x23;_nv006018rm((long)b,(long)h);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv059885rm)printf("%x _nv059885rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv059886rm)printf("%x _nv059886rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv059889rm)printf("%x _nv059889rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv059890rm)printf("%x _nv059890rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv059891rm)printf("%x _nv059891rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv059892rm)printf("%x _nv059892rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv059893rm)printf("%x _nv059893rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv059895rm)printf("%x _nv059895rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv059896rm)printf("%x _nv059896rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv059897rm)printf("%x _nv059897rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv059898rm)printf("%x _nv059898rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv059899rm)printf("%x _nv059899rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv059900rm)printf("%x _nv059900rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv059901rm)printf("%x _nv059901rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv059908rm)printf("%x _nv059908rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv059909rm)printf("%x _nv059909rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv059912rm)printf("%x _nv059912rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv059913rm)printf("%x _nv059913rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv059915rm)printf("%x _nv059915rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv059917rm)printf("%x _nv059917rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv059918rm)printf("%x _nv059918rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv059919rm)printf("%x _nv059919rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv059920rm)printf("%x _nv059920rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv059921rm)printf("%x _nv059921rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv059922rm)printf("%x _nv059922rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv059923rm)printf("%x _nv059923rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv059924rm)printf("%x _nv059924rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv059925rm)printf("%x _nv059925rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv059927rm)printf("%x _nv059927rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv059928rm)printf("%x _nv059928rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv059929rm)printf("%x _nv059929rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv059930rm)printf("%x _nv059930rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv059937rm)printf("%x _nv059937rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv059938rm)printf("%x _nv059938rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv059939rm)printf("%x _nv059939rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv059941rm)printf("%x _nv059941rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv059942rm)printf("%x _nv059942rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv059943rm)printf("%x _nv059943rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv059944rm)printf("%x _nv059944rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv059945rm)printf("%x _nv059945rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv059946rm)printf("%x _nv059946rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv059947rm)printf("%x _nv059947rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv059948rm)printf("%x _nv059948rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv059949rm)printf("%x _nv059949rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv059950rm)printf("%x _nv059950rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv059952rm)printf("%x _nv059952rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv059953rm)printf("%x _nv059953rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv059954rm)printf("%x _nv059954rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv059955rm)printf("%x _nv059955rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv059956rm)printf("%x _nv059956rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv059957rm)printf("%x _nv059957rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv059958rm)printf("%x _nv059958rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv059959rm)printf("%x _nv059959rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv059960rm)printf("%x _nv059960rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv059961rm)printf("%x _nv059961rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv059962rm)printf("%x _nv059962rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv059963rm)printf("%x _nv059963rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv059964rm)printf("%x _nv059964rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv059965rm)printf("%x _nv059965rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv059966rm)printf("%x _nv059966rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv059970rm)printf("%x _nv059970rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv059971rm)printf("%x _nv059971rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv059972rm)printf("%x _nv059972rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv059973rm)printf("%x _nv059973rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv059974rm)printf("%x _nv059974rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv059975rm)printf("%x _nv059975rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv059978rm)printf("%x _nv059978rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv059979rm)printf("%x _nv059979rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv059996rm)printf("%x _nv059996rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv059997rm)printf("%x _nv059997rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv060000rm)printf("%x _nv060000rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv060001rm)printf("%x _nv060001rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv060002rm)printf("%x _nv060002rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv060006rm)printf("%x _nv060006rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv060007rm)printf("%x _nv060007rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv060043rm)printf("%x _nv060043rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv060044rm)printf("%x _nv060044rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv060045rm)printf("%x _nv060045rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv060046rm)printf("%x _nv060046rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv060075rm)printf("%x _nv060075rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv060076rm)printf("%x _nv060076rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv060077rm)printf("%x _nv060077rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv060087rm)printf("%x _nv060087rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv060088rm)printf("%x _nv060088rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv060108rm)printf("%x _nv060108rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv060109rm)printf("%x _nv060109rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv060110rm)printf("%x _nv060110rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv060111rm)printf("%x _nv060111rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv060112rm)printf("%x _nv060112rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv060113rm)printf("%x _nv060113rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv060114rm)printf("%x _nv060114rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv060118rm)printf("%x _nv060118rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv060119rm)printf("%x _nv060119rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv060123rm)printf("%x _nv060123rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv060124rm)printf("%x _nv060124rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv060139rm)printf("%x _nv060139rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv060140rm)printf("%x _nv060140rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv060144rm)printf("%x _nv060144rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv060146rm)printf("%x _nv060146rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv060147rm)printf("%x _nv060147rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv060148rm)printf("%x _nv060148rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv060149rm)printf("%x _nv060149rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv060150rm)printf("%x _nv060150rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv060152rm)printf("%x _nv060152rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv060153rm)printf("%x _nv060153rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv060154rm)printf("%x _nv060154rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv060155rm)printf("%x _nv060155rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv060168rm)printf("%x _nv060168rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv060169rm)printf("%x _nv060169rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv060170rm)printf("%x _nv060170rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv060171rm)printf("%x _nv060171rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv060173rm)printf("%x _nv060173rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv060174rm)printf("%x _nv060174rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv060175rm)printf("%x _nv060175rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv060176rm)printf("%x _nv060176rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv060177rm)printf("%x _nv060177rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv060178rm)printf("%x _nv060178rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv060182rm)printf("%x _nv060182rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv060183rm)printf("%x _nv060183rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv060185rm)printf("%x _nv060185rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv060186rm)printf("%x _nv060186rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv060188rm)printf("%x _nv060188rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv060189rm)printf("%x _nv060189rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv060190rm)printf("%x _nv060190rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv060191rm)printf("%x _nv060191rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv060194rm)printf("%x _nv060194rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv060195rm)printf("%x _nv060195rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv060196rm)printf("%x _nv060196rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv060197rm)printf("%x _nv060197rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv060201rm)printf("%x _nv060201rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv060202rm)printf("%x _nv060202rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv060203rm)printf("%x _nv060203rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv060210rm)printf("%x _nv060210rm\n",o);
for(unsigned o=0x100;o<0x300;o+=8)if(*(void**)(b+o)==(void*)_nv060211rm)printf("%x _nv060211rm\n",o);
return 0;}
