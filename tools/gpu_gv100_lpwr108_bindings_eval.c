/* Original inferred005862 HAL setter, isolated address-only fixture. No original machine code or hardware execution. */
#include <stdint.h>
#include <stdbool.h>
#include <stdio.h>
#include <string.h>
typedef void code(void);typedef uint8_t byte;typedef int8_t sbyte;typedef uint16_t ushort;typedef uint32_t uint;typedef uint64_t ulong;
void _nv019143rm(void){}
void _nv019144rm(void){}
void _nv019145rm(void){}
void _nv019146rm(void){}
void _nv019147rm(void){}
void _nv019148rm(void){}
void _nv019149rm(void){}
void _nv019150rm(void){}
void _nv019151rm(void){}
void _nv019152rm(void){}
void _nv019153rm(void){}
void _nv019154rm(void){}
void _nv019155rm(void){}
void _nv019156rm(void){}
void _nv019158rm(void){}
void _nv019159rm(void){}
void _nv019160rm(void){}
void _nv019161rm(void){}
void _nv019162rm(void){}
void _nv019163rm(void){}
void _nv019164rm(void){}
void _nv019167rm(void){}
void _nv019168rm(void){}
void _nv019169rm(void){}
void _nv019170rm(void){}
void _nv019171rm(void){}
void _nv019172rm(void){}
void _nv019173rm(void){}
void _nv019174rm(void){}
void _nv019184rm(void){}
void _nv019185rm(void){}
void _nv019186rm(void){}
void _nv019187rm(void){}
void _nv019195rm(void){}
void _nv019196rm(void){}
void _nv019197rm(void){}
void _nv019198rm(void){}
void _nv019199rm(void){}
void _nv019200rm(void){}
void _nv019201rm(void){}
void _nv019202rm(void){}
void _nv019203rm(void){}
void _nv019221rm(void){}
void _nv019222rm(void){}
void _nv019223rm(void){}
void _nv019224rm(void){}
void _nv019225rm(void){}
void _nv019226rm(void){}
void _nv019227rm(void){}
void _nv019228rm(void){}
void _nv019229rm(void){}
void _nv019230rm(void){}
void _nv019231rm(void){}
void _nv019234rm(void){}
void _nv019235rm(void){}
void _nv019236rm(void){}
void _nv019237rm(void){}
void _nv019238rm(void){}
void _nv019239rm(void){}
void _nv019240rm(void){}
void _nv019241rm(void){}
void _nv019242rm(void){}
void _nv019243rm(void){}
void _nv019244rm(void){}
void _nv019245rm(void){}
void _nv019246rm(void){}
void _nv019247rm(void){}
void _nv019248rm(void){}
void _nv019249rm(void){}
void _nv019250rm(void){}
void _nv019251rm(void){}
void _nv019252rm(void){}
void _nv019253rm(void){}
void _nv019254rm(void){}
void _nv019255rm(void){}
void _nv019256rm(void){}
void _nv019257rm(void){}
void _nv019258rm(void){}
void _nv019259rm(void){}
void _nv019260rm(void){}
void _nv019261rm(void){}
void _nv019262rm(void){}
void _nv019263rm(void){}
void _nv019264rm(void){}
void _nv019265rm(void){}
void _nv019266rm(void){}
void _nv019267rm(void){}
void _nv019268rm(void){}
void _nv019269rm(void){}
void _nv019270rm(void){}
void _nv019271rm(void){}
void _nv019272rm(void){}
void _nv019273rm(void){}
void _nv019277rm(void){}
void _nv019278rm(void){}
void _nv019279rm(void){}
void _nv019280rm(void){}
void _nv019284rm(void){}
void _nv019285rm(void){}
void _nv019286rm(void){}
void _nv019287rm(void){}
void _nv019288rm(void){}
void _nv019289rm(void){}
void _nv019290rm(void){}
void _nv019291rm(void){}
void _nv019292rm(void){}
void _nv019293rm(void){}
void _nv019294rm(void){}
void _nv019295rm(void){}
void _nv019296rm(void){}
void _nv019297rm(void){}
void _nv019298rm(void){}
void _nv019299rm(void){}
void _nv019300rm(void){}
void _nv019301rm(void){}
void _nv019302rm(void){}
void _nv019303rm(void){}
void _nv019304rm(void){}
void _nv019305rm(void){}
void _nv019306rm(void){}
void _nv019307rm(void){}
void _nv019308rm(void){}
void _nv019309rm(void){}
void _nv019310rm(void){}
void _nv019311rm(void){}
void _nv019312rm(void){}
void _nv019313rm(void){}
void _nv019314rm(void){}
void _nv019320rm(void){}
void _nv019321rm(void){}
/* Inferred Ghidra 12.2 pseudocode; not original source.
 * input_sha256: 5269a23ffba19a17fe16f076463e7ad4151254659441d1711bee6c6221ff6f4b
 * entry: 06de6d70 name: _nv005862rm
 * per_function_timeout_seconds: 60
 */


void _nv005862rm(long param_1,long param_2)

{
  ushort uVar1;
  ushort uVar2;
  ushort uVar3;
  byte bVar4;
  sbyte sVar5;
  byte bVar6;
  uint uVar7;
  code *pcVar8;
  uint uVar9;
  uint uVar10;
  ulong uVar11;
  bool bVar12;
  
  uVar1 = *(ushort *)(param_2 + 0x10);
  uVar2 = *(ushort *)(param_2 + 0x12);
  uVar3 = uVar1 >> 5;
  uVar9 = (uint)uVar1;
  bVar4 = (byte)uVar1;
  if (uVar3 == 0) {
    if ((0x1f000000UL >> (uVar9 & 0x1f) & 1) == 0) {
      *(code **)(param_1 + 0x48) = _nv019187rm;
      *(code **)(param_1 + 0x50) = _nv019185rm;
    }
    else {
      *(code **)(param_1 + 0x48) = _nv019186rm;
      *(code **)(param_1 + 0x50) = _nv019184rm;
    }
LAB_06de6daa:
    *(code **)(param_1 + 0x58) = _nv019174rm;
LAB_06de6db2:
    *(code **)(param_1 + 0x60) = _nv019240rm;
joined_r0x06de70b5:
    if (uVar3 == 1) {
      uVar7 = uVar9 & 0x1f;
      if ((0x9f00000UL >> uVar7 & 1) != 0) goto LAB_06de6f20;
      *(code **)(param_1 + 0x68) = _nv019248rm;
      if (uVar7 == 0x1d) goto LAB_06de79c0;
      if (uVar7 == 0x1e) goto LAB_06de7984;
LAB_06de6dd6:
      *(code **)(param_1 + 0x70) = _nv019252rm;
LAB_06de6dde:
      if (uVar3 != 1) goto LAB_06de6de8;
LAB_06de7996:
      uVar7 = uVar9 & 0x1f;
      if ((0x9f00000UL >> uVar7 & 1) != 0) goto LAB_06de6f30;
      if (uVar7 == 0x1d) goto LAB_06de7960;
      if (uVar7 == 0x1e) goto LAB_06de7914;
LAB_06de6df2:
      *(code **)(param_1 + 0x78) = _nv019244rm;
LAB_06de6dfa:
      if (uVar3 != 1) goto LAB_06de6e04;
LAB_06de7926:
      uVar7 = uVar9 & 0x1f;
      if ((0x9f00000UL >> uVar7 & 1) != 0) {
        *(code **)(param_1 + 0x80) = _nv019251rm;
        *(code **)(param_1 + 0x88) = _nv019257rm;
        if (uVar7 == 0x1e) {
          uVar7 = 0x1e;
          goto LAB_06de6f57;
        }
        goto LAB_06de7873;
      }
      *(code **)(param_1 + 0x80) = _nv019250rm;
      if (uVar7 == 0x1d) goto LAB_06de78e8;
      if (uVar7 == 0x1e) goto LAB_06de7850;
LAB_06de6e19:
      *(code **)(param_1 + 0x88) = _nv019256rm;
    }
    else {
      *(code **)(param_1 + 0x68) = _nv019248rm;
      if (uVar3 != 2) goto LAB_06de6dd6;
      if ((2U >> (uVar9 & 0x1f) & 1) != 0) {
LAB_06de79c0:
        *(code **)(param_1 + 0x70) = _nv019254rm;
        goto LAB_06de6dde;
      }
      if ((uVar9 & 0x1f) != 2) goto LAB_06de6dd6;
LAB_06de7984:
      *(code **)(param_1 + 0x70) = _nv019255rm;
      if (uVar3 == 1) goto LAB_06de7996;
LAB_06de6de8:
      if (uVar3 != 2) goto LAB_06de6df2;
      if ((2U >> (uVar9 & 0x1f) & 1) != 0) {
LAB_06de7960:
        *(code **)(param_1 + 0x78) = _nv019246rm;
        goto LAB_06de6dfa;
      }
      if ((uVar9 & 0x1f) != 2) goto LAB_06de6df2;
LAB_06de7914:
      *(code **)(param_1 + 0x78) = _nv019247rm;
      if (uVar3 == 1) goto LAB_06de7926;
LAB_06de6e04:
      *(code **)(param_1 + 0x80) = _nv019250rm;
      if (uVar3 != 2) goto LAB_06de6e19;
      if ((2U >> (uVar9 & 0x1f) & 1) == 0) {
        if ((uVar9 & 0x1f) != 2) goto LAB_06de6e19;
LAB_06de7850:
        *(code **)(param_1 + 0x88) = _nv019259rm;
      }
      else {
LAB_06de78e8:
        *(code **)(param_1 + 0x88) = _nv019258rm;
      }
    }
    if (uVar3 == 1) {
      uVar7 = uVar9 & 0x1f;
      if (uVar7 == 0x1e) goto LAB_06de6f57;
LAB_06de7873:
      pcVar8 = _nv019143rm;
      if ((0x9f00000UL >> (sbyte)uVar7 & 1) != 0) {
        pcVar8 = _nv019144rm;
      }
      *(code **)(param_1 + 0x90) = pcVar8;
      uVar7 = uVar9 & 0x1f;
      pcVar8 = _nv019285rm;
      if ((0x9f00000UL >> (sbyte)uVar7 & 1) == 0) {
        pcVar8 = _nv019284rm;
      }
      *(code **)(param_1 + 0x98) = pcVar8;
      if (uVar7 != 10) goto LAB_06de78cc;
LAB_06de6f76:
      *(code **)(param_1 + 0xa0) = _nv019301rm;
      goto LAB_06de6f81;
    }
    if (uVar3 == 2) {
      uVar7 = uVar9 & 0x1f;
      if (uVar7 == 2) {
        *(code **)(param_1 + 0x90) = _nv019146rm;
        *(code **)(param_1 + 0x98) = _nv019287rm;
      }
      else {
        *(code **)(param_1 + 0x90) = _nv019143rm;
        *(code **)(param_1 + 0x98) = _nv019284rm;
      }
      uVar11 = 0x3e0L >> (sbyte)uVar7;
      uVar10 = (uint)uVar11 & 1;
      if ((0xc00UL >> uVar7 & 1) == 0) {
        if ((uVar11 & 1) == 0) {
          pcVar8 = _nv019308rm;
          if ((6UL >> (sbyte)uVar7 & 1) != 0) {
            pcVar8 = _nv019303rm;
          }
          *(code **)(param_1 + 0xa0) = pcVar8;
          uVar10 = (uint)(0x3e0L >> (bVar4 & 0x1f)) & 1;
        }
        else {
          *(code **)(param_1 + 0xa0) = _nv019305rm;
        }
      }
      else {
        *(code **)(param_1 + 0xa0) = _nv019306rm;
      }
      pcVar8 = _nv019199rm;
      if ((0xfe6UL >> (bVar4 & 0x1f) & 1) != 0) {
        pcVar8 = _nv019198rm;
      }
      *(code **)(param_1 + 0xa8) = pcVar8;
      if (uVar10 == 0) {
        pcVar8 = _nv019195rm;
        if ((0xc06UL >> (bVar4 & 0x1f) & 1) == 0) {
          pcVar8 = _nv019197rm;
        }
        *(code **)(param_1 + 0xb0) = pcVar8;
LAB_06de7d44:
        if ((0x3e0UL >> (uVar9 & 0x1f) & 1) != 0) goto LAB_06de75e6;
        uVar11 = 0xc06L >> (uVar9 & 0x1f);
        goto joined_r0x06de6ec0;
      }
      *(code **)(param_1 + 0xb0) = _nv019196rm;
LAB_06de75e6:
      *(code **)(param_1 + 0xb8) = _nv019201rm;
      goto LAB_06de75f1;
    }
    *(code **)(param_1 + 0x90) = _nv019143rm;
    *(code **)(param_1 + 0x98) = _nv019284rm;
    if (uVar3 == 1) goto LAB_06de6e58;
    *(code **)(param_1 + 0xa0) = _nv019308rm;
    *(code **)(param_1 + 0xa8) = _nv019199rm;
    *(code **)(param_1 + 0xb0) = _nv019197rm;
    if (uVar3 == 2) goto LAB_06de7d44;
    *(code **)(param_1 + 0xb8) = _nv019203rm;
    if (uVar3 == 0) {
      pcVar8 = _nv019279rm;
      if ((0xff000000UL >> (bVar4 & 0x1f) & 1) != 0) {
        pcVar8 = _nv019280rm;
      }
      *(code **)(param_1 + 0xc0) = pcVar8;
      goto LAB_06de7158;
    }
    *(code **)(param_1 + 0xc0) = _nv019279rm;
    if (uVar3 != 2) goto LAB_06de760f;
LAB_06de7c20:
    bVar6 = (byte)(uVar9 & 0x1f);
    if ((0xfe0UL >> (uVar9 & 0x1f) & 1) == 0) {
      *(code **)(param_1 + 200) = _nv019310rm;
LAB_06de7f4b:
      bVar6 = (byte)(uVar9 & 0x1f);
      if ((0xfe0UL >> (uVar9 & 0x1f) & 1) != 0) goto LAB_06de7c3f;
      *(code **)(param_1 + 0xd0) = _nv019151rm;
LAB_06de7f6a:
      bVar6 = bVar4 & 0x1f;
    }
    else {
      *(code **)(param_1 + 200) = _nv019311rm;
LAB_06de7c3f:
      *(code **)(param_1 + 0xd0) = _nv019152rm;
    }
    pcVar8 = _nv019269rm;
    uVar7 = (uint)(0xfe6UL >> bVar6);
    if ((0xfe6UL >> bVar6 & 1) == 0) {
      pcVar8 = _nv019271rm;
    }
    *(code **)(param_1 + 0xd8) = pcVar8;
LAB_06de7c71:
    bVar12 = (uVar7 & 1) == 0;
    pcVar8 = _nv019272rm;
    if (bVar12) {
      pcVar8 = _nv019273rm;
    }
    *(code **)(param_1 + 0xe0) = pcVar8;
    pcVar8 = _nv019277rm;
    if (bVar12) {
      pcVar8 = _nv019278rm;
    }
    *(code **)(param_1 + 0xe8) = pcVar8;
LAB_06de7215:
    *(code **)(param_1 + 0xf0) = _nv019237rm;
    *(code **)(param_1 + 0xf8) = _nv019261rm;
    if (uVar3 == 2) {
      uVar7 = uVar9 & 0x1f;
      sVar5 = (sbyte)uVar7;
      if ((0xfe0UL >> uVar7 & 1) == 0) {
        pcVar8 = _nv019264rm;
        if ((6UL >> sVar5 & 1) == 0) {
          pcVar8 = _nv019267rm;
        }
        *(code **)(param_1 + 0x100) = pcVar8;
        if ((6UL >> uVar7 & 1) != 0) goto LAB_06de77ff;
LAB_06de7b2a:
        if ((0x3e0UL >> uVar7 & 1) == 0) {
          pcVar8 = _nv019291rm;
          if ((0xc00UL >> sVar5 & 1) == 0) {
            pcVar8 = _nv019295rm;
          }
          *(code **)(param_1 + 0x108) = pcVar8;
        }
        else {
          *(code **)(param_1 + 0x108) = _nv019293rm;
        }
      }
      else {
        *(code **)(param_1 + 0x100) = _nv019266rm;
        if ((6UL >> uVar7 & 1) == 0) goto LAB_06de7b2a;
LAB_06de77ff:
        *(code **)(param_1 + 0x108) = _nv019292rm;
      }
      pcVar8 = _nv019226rm;
      if ((0xfe6UL >> sVar5 & 1) != 0) {
        pcVar8 = _nv019225rm;
      }
      *(code **)(param_1 + 0x110) = pcVar8;
    }
    else {
      *(code **)(param_1 + 0x100) = _nv019267rm;
      if (uVar3 == 1) goto LAB_06de76e9;
      *(code **)(param_1 + 0x108) = _nv019295rm;
      *(code **)(param_1 + 0x110) = _nv019226rm;
    }
    *(code **)(param_1 + 0x118) = _nv019299rm;
    if (uVar3 != 2) {
      *(code **)(param_1 + 0x120) = _nv019314rm;
      *(code **)(param_1 + 0x128) = _nv019228rm;
      if (uVar3 == 1) goto LAB_06de7e5b;
      *(code **)(param_1 + 0x130) = _nv019231rm;
LAB_06de72a0:
      *(code **)(param_1 + 0x138) = _nv019162rm;
      goto LAB_06de72ab;
    }
    uVar7 = uVar9 & 0x1f;
    pcVar8 = _nv019314rm;
    if ((2U >> (sbyte)uVar7 & 1) != 0) {
      pcVar8 = _nv019313rm;
    }
    *(code **)(param_1 + 0x120) = pcVar8;
    if ((0xfe6UL >> uVar7 & 1) != 0) {
      *(code **)(param_1 + 0x128) = _nv019227rm;
      if ((0xfe0UL >> uVar7 & 1) == 0) goto LAB_06de7aba;
LAB_06de7458:
      *(code **)(param_1 + 0x130) = _nv019230rm;
LAB_06de7463:
      if ((0xc00UL >> (uVar9 & 0x1f) & 1) != 0) goto LAB_06de7472;
LAB_06de7ae3:
      uVar7 = uVar9 & 0x1f;
      if ((0x3e0UL >> uVar7 & 1) != 0) {
        *(code **)(param_1 + 0x138) = _nv019160rm;
        goto joined_r0x06de7485;
      }
      if ((2U >> uVar7 & 1) == 0) {
        if (uVar7 != 2) goto LAB_06de72a0;
        goto LAB_06de77a3;
      }
      goto LAB_06de7dd0;
    }
    *(code **)(param_1 + 0x128) = _nv019228rm;
    if ((0xfe0UL >> uVar7 & 1) != 0) goto LAB_06de7458;
LAB_06de7aba:
    if ((6UL >> uVar7 & 1) == 0) {
      *(code **)(param_1 + 0x130) = _nv019231rm;
      goto LAB_06de7463;
    }
    *(code **)(param_1 + 0x130) = _nv019229rm;
    if ((0xc00UL >> uVar7 & 1) == 0) goto LAB_06de7ae3;
LAB_06de7472:
    *(code **)(param_1 + 0x138) = _nv019161rm;
joined_r0x06de7485:
    if ((uVar9 & 0x1f) == 1) {
LAB_06de72bf:
      *(code **)(param_1 + 0x140) = _nv019154rm;
    }
    else {
      if ((uVar9 & 0x1f) != 2) goto LAB_06de73f2;
LAB_06de7339:
      *(code **)(param_1 + 0x140) = _nv019155rm;
    }
  }
  else {
    *(code **)(param_1 + 0x48) = _nv019187rm;
    *(code **)(param_1 + 0x50) = _nv019185rm;
    if (uVar3 != 1) {
      if (uVar3 != 2) goto LAB_06de6daa;
      uVar7 = uVar1 & 0x1f;
      if ((0xc00UL >> uVar7 & 1) != 0) {
        *(code **)(param_1 + 0x58) = _nv019168rm;
        if (uVar7 != 1) goto LAB_06de70a0;
        goto LAB_06de7b79;
      }
      if ((0x3e0UL >> uVar7 & 1) == 0) {
        pcVar8 = _nv019174rm;
        if ((6UL >> (sbyte)uVar7 & 1) != 0) {
          pcVar8 = _nv019170rm;
        }
        *(code **)(param_1 + 0x58) = pcVar8;
      }
      else {
        *(code **)(param_1 + 0x58) = _nv019172rm;
      }
      if (uVar7 == 1) goto LAB_06de7b79;
LAB_06de70a0:
      if (uVar7 != 2) goto LAB_06de6db2;
LAB_06de70a9:
      *(code **)(param_1 + 0x60) = _nv019243rm;
      goto joined_r0x06de70b5;
    }
    uVar7 = uVar1 & 0x1f;
    if (uVar7 != 0x1c) {
      if (uVar7 != 0x1f) {
        if ((0xf800UL >> uVar7 & 1) == 0) {
          if ((0x1f00000UL >> uVar7 & 1) == 0) {
            pcVar8 = _nv019174rm;
            if ((0x60000000UL >> (sbyte)uVar7 & 1) != 0) {
              pcVar8 = _nv019170rm;
            }
            *(code **)(param_1 + 0x58) = pcVar8;
          }
          else {
            *(code **)(param_1 + 0x58) = _nv019167rm;
          }
        }
        else {
          *(code **)(param_1 + 0x58) = _nv019169rm;
        }
        goto LAB_06de6f08;
      }
      *(code **)(param_1 + 0x58) = _nv019171rm;
LAB_06de7a08:
      if (uVar7 != 0x1d) {
        if (uVar7 == 0x1e) goto LAB_06de70a9;
        goto LAB_06de6db2;
      }
LAB_06de7b79:
      *(code **)(param_1 + 0x60) = _nv019242rm;
      goto joined_r0x06de70b5;
    }
    *(code **)(param_1 + 0x58) = _nv019173rm;
LAB_06de6f08:
    if ((0x9f00000UL >> uVar7 & 1) == 0) goto LAB_06de7a08;
    *(code **)(param_1 + 0x60) = _nv019241rm;
LAB_06de6f20:
    *(code **)(param_1 + 0x68) = _nv019249rm;
    *(code **)(param_1 + 0x70) = _nv019253rm;
LAB_06de6f30:
    *(code **)(param_1 + 0x78) = _nv019245rm;
    *(code **)(param_1 + 0x80) = _nv019251rm;
    *(code **)(param_1 + 0x88) = _nv019257rm;
    if (uVar7 != 0x1e) goto LAB_06de7873;
LAB_06de6f57:
    *(code **)(param_1 + 0x90) = _nv019145rm;
    *(code **)(param_1 + 0x98) = _nv019286rm;
    if (uVar7 == 10) goto LAB_06de6f76;
LAB_06de78cc:
    if (uVar7 == 0x1c) {
      *(code **)(param_1 + 0xa0) = _nv019307rm;
LAB_06de6f81:
      pcVar8 = _nv019198rm;
      if ((0xe0000000UL >> uVar7 & 1) == 0) {
LAB_06de6f94:
        pcVar8 = _nv019199rm;
      }
      *(code **)(param_1 + 0xa8) = pcVar8;
      if ((0xe0000000UL >> (uVar9 & 0x1f) & 1) != 0) goto LAB_06de6ea3;
      *(code **)(param_1 + 0xb0) = _nv019197rm;
      if ((uVar9 & 0x1f) == 0x1f) goto LAB_06de6fcb;
LAB_06de6eb7:
      uVar11 = 0x60000000L >> (uVar9 & 0x1f);
joined_r0x06de6ec0:
      if ((uVar11 & 1) == 0) {
        pcVar8 = _nv019203rm;
      }
      else {
        pcVar8 = _nv019200rm;
      }
      *(code **)(param_1 + 0xb8) = pcVar8;
      if (uVar3 == 1) goto LAB_06de6fe9;
LAB_06de75f1:
      *(code **)(param_1 + 0xc0) = _nv019279rm;
      if (uVar3 == 2) goto LAB_06de7c20;
      if (uVar3 == 0) {
LAB_06de7158:
        if ((0xff000000UL >> (uVar9 & 0x1f) & 1) == 0) goto LAB_06de718c;
        *(code **)(param_1 + 200) = _nv019312rm;
LAB_06de71b4:
        pcVar8 = _nv019153rm;
        if ((0xff000000UL >> (bVar4 & 0x1f) & 1) == 0) {
          pcVar8 = _nv019151rm;
        }
        *(code **)(param_1 + 0xd0) = pcVar8;
      }
      else {
LAB_06de760f:
        *(code **)(param_1 + 200) = _nv019310rm;
        if (uVar3 == 1) goto LAB_06de7628;
LAB_06de71ab:
        if (uVar3 == 0) goto LAB_06de71b4;
        if (uVar3 == 1) goto LAB_06de7636;
        *(code **)(param_1 + 0xd0) = _nv019151rm;
        if (uVar3 == 2) goto LAB_06de7f6a;
      }
LAB_06de71dd:
      pcVar8 = _nv019271rm;
LAB_06de71e4:
      *(code **)(param_1 + 0xd8) = pcVar8;
      if (uVar3 == 1) {
joined_r0x06de816e:
        if ((0xe0000000UL >> (uVar9 & 0x1f) & 1) == 0) goto LAB_06de7cd9;
        *(code **)(param_1 + 0xe0) = _nv019272rm;
        *(code **)(param_1 + 0xe8) = _nv019277rm;
        goto LAB_06de7698;
      }
      if (uVar3 == 2) {
        uVar7 = (uint)(0xfe6L >> (bVar4 & 0x1f));
        goto LAB_06de7c71;
      }
      *(code **)(param_1 + 0xe0) = _nv019273rm;
      *(code **)(param_1 + 0xe8) = _nv019278rm;
      goto LAB_06de7215;
    }
    if (uVar7 == 0x1f) {
      *(code **)(param_1 + 0xa0) = _nv019304rm;
      goto LAB_06de6f81;
    }
LAB_06de6e58:
    uVar7 = uVar9 & 0x1f;
    if ((0x8f800UL >> uVar7 & 1) == 0) {
      if ((0x9f00000UL >> uVar7 & 1) == 0) {
        pcVar8 = _nv019308rm;
        if ((0x60000000UL >> (sbyte)uVar7 & 1) != 0) {
          pcVar8 = _nv019303rm;
        }
        *(code **)(param_1 + 0xa0) = pcVar8;
      }
      else {
        *(code **)(param_1 + 0xa0) = _nv019300rm;
      }
    }
    else {
      *(code **)(param_1 + 0xa0) = _nv019302rm;
    }
    if ((0xe0000000UL >> uVar7 & 1) == 0) goto LAB_06de6f94;
    *(code **)(param_1 + 0xa8) = _nv019198rm;
LAB_06de6ea3:
    *(code **)(param_1 + 0xb0) = _nv019195rm;
    if ((uVar9 & 0x1f) != 0x1f) goto LAB_06de6eb7;
LAB_06de6fcb:
    if (((uVar2 & 0xffe0) == 0) && ((uVar2 & 0x1f) == 1)) {
      *(code **)(param_1 + 0xb8) = _nv019202rm;
    }
    else {
      *(code **)(param_1 + 0xb8) = _nv019200rm;
    }
LAB_06de6fe9:
    uVar7 = uVar9 & 0x1f;
    if ((0x3efUL >> uVar7 & 1) == 0) {
      *(code **)(param_1 + 0xc0) = _nv019279rm;
      if (uVar7 == 10) goto LAB_06de7e30;
LAB_06de718c:
      *(code **)(param_1 + 200) = _nv019310rm;
      if (uVar3 != 1) {
        if (uVar3 != 2) goto LAB_06de71ab;
        goto LAB_06de7f4b;
      }
LAB_06de7628:
      if ((uVar9 & 0x1f) != 10) goto LAB_06de7636;
LAB_06de7e3b:
      *(code **)(param_1 + 0xd0) = _nv019150rm;
    }
    else {
      *(code **)(param_1 + 0xc0) = _nv019280rm;
      if (uVar7 == 10) {
LAB_06de7e30:
        *(code **)(param_1 + 200) = _nv019309rm;
        goto LAB_06de7e3b;
      }
      *(code **)(param_1 + 200) = _nv019312rm;
LAB_06de7636:
      pcVar8 = _nv019151rm;
      if ((0x3efUL >> (bVar4 & 0x1f) & 1) != 0) {
        pcVar8 = _nv019153rm;
      }
      *(code **)(param_1 + 0xd0) = pcVar8;
    }
    uVar7 = uVar9 & 0x1f;
    if (uVar7 != 0x1c) {
      if ((0x9f00000UL >> uVar7 & 1) == 0) {
        pcVar8 = _nv019269rm;
        if ((0xe0000000UL >> uVar7 & 1) == 0) goto LAB_06de71dd;
        goto LAB_06de71e4;
      }
      *(code **)(param_1 + 0xd8) = _nv019268rm;
      goto joined_r0x06de816e;
    }
    *(code **)(param_1 + 0xd8) = _nv019270rm;
LAB_06de7cd9:
    *(code **)(param_1 + 0xe0) = _nv019273rm;
    *(code **)(param_1 + 0xe8) = _nv019278rm;
LAB_06de7698:
    uVar7 = uVar9 & 0x1f;
    sVar5 = (sbyte)uVar7;
    if ((0x400UL >> sVar5 & 1) == 0) {
      if ((0x10000000UL >> sVar5 & 1) != 0) {
        *(code **)(param_1 + 0xf0) = _nv019236rm;
        goto LAB_06de7bf4;
      }
      if ((0x9f8f800UL >> uVar7 & 1) == 0) {
        *(code **)(param_1 + 0xf0) = _nv019237rm;
        goto LAB_06de76ca;
      }
      *(code **)(param_1 + 0xf0) = _nv019235rm;
      *(code **)(param_1 + 0xf8) = _nv019261rm;
      if (uVar7 != 0x1f) goto LAB_06de7eb3;
LAB_06de7e85:
      *(code **)(param_1 + 0x100) = _nv019265rm;
    }
    else {
      *(code **)(param_1 + 0xf0) = _nv019234rm;
      if ((0x10000000UL >> sVar5 & 1) == 0) {
LAB_06de76ca:
        *(code **)(param_1 + 0xf8) = _nv019261rm;
      }
      else {
LAB_06de7bf4:
        *(code **)(param_1 + 0xf8) = _nv019260rm;
      }
      if ((0x400UL >> sVar5 & 1) == 0) {
        if (uVar7 == 0x1f) goto LAB_06de7e85;
LAB_06de7eb3:
        if ((0x9f8f800UL >> uVar7 & 1) == 0) {
          pcVar8 = _nv019267rm;
          if ((0x60000000UL >> sVar5 & 1) != 0) {
            pcVar8 = _nv019264rm;
          }
          *(code **)(param_1 + 0x100) = pcVar8;
        }
        else {
          *(code **)(param_1 + 0x100) = _nv019263rm;
        }
      }
      else {
        *(code **)(param_1 + 0x100) = _nv019262rm;
      }
    }
LAB_06de76e9:
    uVar7 = uVar9 & 0x1f;
    if (uVar7 == 0x1c) {
      *(code **)(param_1 + 0x108) = _nv019294rm;
LAB_06de76fd:
      pcVar8 = _nv019225rm;
      if ((0xf0000000UL >> (sbyte)uVar7 & 1) == 0) {
        pcVar8 = _nv019226rm;
      }
      *(code **)(param_1 + 0x110) = pcVar8;
    }
    else {
      if ((0x60000000UL >> uVar7 & 1) != 0) {
        *(code **)(param_1 + 0x108) = _nv019290rm;
        goto LAB_06de76fd;
      }
      uVar7 = uVar9 & 0x1f;
      if ((0x8f800UL >> uVar7 & 1) == 0) {
        if ((0x9f00000UL >> uVar7 & 1) == 0) {
          pcVar8 = _nv019295rm;
          if (uVar7 == 0x1f) {
            pcVar8 = _nv019291rm;
          }
          *(code **)(param_1 + 0x108) = pcVar8;
        }
        else {
          *(code **)(param_1 + 0x108) = _nv019288rm;
        }
      }
      else {
        *(code **)(param_1 + 0x108) = _nv019289rm;
      }
      if ((0xf0000000UL >> uVar7 & 1) == 0) {
        *(code **)(param_1 + 0x110) = _nv019226rm;
      }
      else {
        *(code **)(param_1 + 0x110) = _nv019225rm;
      }
    }
    uVar7 = uVar9 & 0x1f;
    pcVar8 = _nv019299rm;
    if ((0x3e0UL >> (sbyte)uVar7 & 1) != 0) {
      pcVar8 = _nv019298rm;
    }
    *(code **)(param_1 + 0x118) = pcVar8;
    pcVar8 = _nv019313rm;
    if (uVar7 != 0x1d) {
      pcVar8 = _nv019314rm;
    }
    *(code **)(param_1 + 0x120) = pcVar8;
    if ((0xe0000000UL >> uVar7 & 1) == 0) {
      *(code **)(param_1 + 0x128) = _nv019228rm;
LAB_06de7e5b:
      if ((0xe0000000UL >> (uVar9 & 0x1f) & 1) != 0) goto LAB_06de7780;
      *(code **)(param_1 + 0x130) = _nv019231rm;
    }
    else {
      *(code **)(param_1 + 0x128) = _nv019227rm;
LAB_06de7780:
      *(code **)(param_1 + 0x130) = _nv019229rm;
    }
    if ((uVar9 & 0x1f) == 0x1d) {
LAB_06de7dd0:
      *(code **)(param_1 + 0x138) = _nv019158rm;
    }
    else {
      if ((0xc0000000UL >> (uVar9 & 0x1f) & 1) == 0) goto LAB_06de72a0;
LAB_06de77a3:
      *(code **)(param_1 + 0x138) = _nv019159rm;
    }
LAB_06de72ab:
    if (uVar3 == 1) {
      if ((uVar9 & 0x1f) != 0x1d) {
        if ((uVar9 & 0x1f) != 0x1e) goto LAB_06de73f2;
        goto LAB_06de7339;
      }
      goto LAB_06de72bf;
    }
    if (uVar3 == 2) goto joined_r0x06de7485;
LAB_06de73f2:
    *(code **)(param_1 + 0x140) = _nv019156rm;
  }
  if (uVar3 == 1) {
    if ((0xe0000000UL >> (uVar9 & 0x1f) & 1) == 0) {
      *(code **)(param_1 + 0x148) = _nv019321rm;
      *(code **)(param_1 + 0x150) = _nv019224rm;
    }
    else {
      *(code **)(param_1 + 0x148) = _nv019320rm;
      *(code **)(param_1 + 0x150) = _nv019223rm;
    }
    if ((0x60000000UL >> (uVar9 & 0x1f) & 1) == 0) {
      *(code **)(param_1 + 0x158) = _nv019164rm;
      *(code **)(param_1 + 0x160) = _nv019297rm;
    }
    else {
      *(code **)(param_1 + 0x158) = _nv019163rm;
      *(code **)(param_1 + 0x160) = _nv019297rm;
    }
    if ((0xe0000000UL >> (uVar9 & 0x1f) & 1) == 0) {
      *(code **)(param_1 + 0x168) = _nv019221rm;
      *(code **)(param_1 + 0x170) = _nv019239rm;
    }
    else {
      *(code **)(param_1 + 0x168) = _nv019222rm;
      *(code **)(param_1 + 0x170) = _nv019239rm;
    }
    if ((0x9f8ffe0UL >> (uVar9 & 0x1f) & 1) != 0) {
      *(code **)(param_1 + 0x178) = _nv019149rm;
      return;
    }
    if ((0xf0000000UL >> (uVar9 & 0x1f) & 1) != 0) {
      *(code **)(param_1 + 0x178) = _nv019148rm;
      return;
    }
    goto LAB_06de731c;
  }
  if (uVar3 != 2) {
    *(code **)(param_1 + 0x148) = _nv019321rm;
    *(code **)(param_1 + 0x150) = _nv019224rm;
    *(code **)(param_1 + 0x158) = _nv019164rm;
    *(code **)(param_1 + 0x160) = _nv019297rm;
    *(code **)(param_1 + 0x168) = _nv019221rm;
    *(code **)(param_1 + 0x170) = _nv019239rm;
    goto LAB_06de731c;
  }
  uVar7 = uVar9 & 0x1f;
  if ((0xfe6UL >> uVar7 & 1) == 0) {
    *(code **)(param_1 + 0x148) = _nv019321rm;
    *(code **)(param_1 + 0x150) = _nv019224rm;
    if ((6UL >> uVar7 & 1) != 0) goto LAB_06de74d9;
LAB_06de7a45:
    *(code **)(param_1 + 0x158) = _nv019164rm;
    if ((0xfe0UL >> (uVar9 & 0x1f) & 1) == 0) goto LAB_06de7a64;
LAB_06de74f3:
    *(code **)(param_1 + 0x160) = _nv019296rm;
  }
  else {
    *(code **)(param_1 + 0x148) = _nv019320rm;
    *(code **)(param_1 + 0x150) = _nv019223rm;
    if ((6UL >> uVar7 & 1) == 0) goto LAB_06de7a45;
LAB_06de74d9:
    *(code **)(param_1 + 0x158) = _nv019163rm;
    if ((0xfe0UL >> uVar7 & 1) != 0) goto LAB_06de74f3;
LAB_06de7a64:
    *(code **)(param_1 + 0x160) = _nv019297rm;
  }
  sVar5 = (sbyte)(uVar9 & 0x1f);
  pcVar8 = _nv019221rm;
  if ((0xfe6UL >> sVar5 & 1) != 0) {
    pcVar8 = _nv019222rm;
  }
  *(code **)(param_1 + 0x168) = pcVar8;
  pcVar8 = _nv019238rm;
  if ((0xc00UL >> sVar5 & 1) == 0) {
    pcVar8 = _nv019239rm;
  }
  *(code **)(param_1 + 0x170) = pcVar8;
  if ((6UL >> (uVar9 & 0x1f) & 1) != 0) {
    *(code **)(param_1 + 0x178) = _nv019148rm;
    return;
  }
LAB_06de731c:
  *(code **)(param_1 + 0x178) = _nv019147rm;
  return;
}


int main(void){
 _Alignas(8) byte o[0x200],h[0x20];
 ushort chips[]={0x23,0x34,0x3d,0x3c};
 code *expected[]={_nv019295rm,_nv019288rm,_nv019290rm,_nv019294rm};
 const char *names[]={"_nv019295rm","_nv019288rm","_nv019290rm","_nv019294rm"};
 for(uint c=0;c<4;c++)for(uint rm=0;rm<3;rm++){
  memset(o,0,sizeof(o));memset(h,0,sizeof(h));
  *(ushort*)(h+0x10)=chips[c];*(ushort*)(h+0x12)=rm;
  _nv005862rm((long)o,(long)h);
  if(*(code**)(o+0x108)!=expected[c])return 1;
  printf("chip%02x RM%u +108=%s\n",chips[c],rm,names[c]);
 }
 return 0;
}
