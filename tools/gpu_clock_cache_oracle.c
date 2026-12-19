/* Literal original inferred020153 base-level cache prefix only. No full
 * factory/real memory-system query/original machine-code/GPU execution. */
#include <stdint.h>
#include <stdbool.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
typedef uint64_t undefined8,ulong;typedef uint32_t undefined4,uint;typedef uint16_t ushort;typedef uint8_t undefined1,byte;typedef void code();
static int DAT_02780000;
static ulong engine_mask;static uint partition_mask,fail_query,diagnostics;
static void _nv020158rm(){abort();}static void _nv047869rm(uint x,...){(void)x;}static void _nv046745rm(uint x){if(x!=0x278)abort();diagnostics++;}
static void engine_getter(long gpu,long memory,ulong *out){(void)gpu;(void)memory;*out=engine_mask;}
static int _nv044886rm(long gpu,long memory,uint *out){(void)gpu;(void)memory;if(fail_query)return 0x51;*out=partition_mask;return 0;}
/* Inferred Ghidra 12.2 pseudocode; not original source.
 * input_sha256: 5269a23ffba19a17fe16f076463e7ad4151254659441d1711bee6c6221ff6f4b
 * entry: 0637c590 name: _nv020153rm
 * per_function_timeout_seconds: 60
 */


/* WARNING: Function: __x86_indirect_thunk_rax replaced with injection: x86_indirect_thunk_rax */

void _nv020153rm(long param_1,long param_2,undefined8 *param_3,long param_4,int *param_5)

{
  int *piVar1;
  int *piVar2;
  undefined8 *puVar3;
  undefined8 *puVar4;
  undefined8 uVar5;
  undefined8 uVar6;
  long lVar7;
  undefined4 uVar8;
  int iVar9;
  uint uVar10;
  long lVar11;
  undefined1 *puVar12;
  undefined8 uVar13;
  undefined8 uVar14;
  uint uVar15;
  ulong uVar16;
  _Alignas(8) byte frame[160]={0};
  long unaff_RBP=(long)(frame+144);
  uint uVar17;
  uint uVar18;
  uint uVar19;
  int *piVar20;
  
  if (param_1 == 0) {
    _nv020158rm(0);
    if (param_2 != 0) goto LAB_0637c5c2;
LAB_06388a70:
    _nv020158rm(0);
    if (param_3 != (undefined8 *)0x0) goto LAB_0637c5cb;
LAB_06388a80:
    _nv020158rm(0);
    iVar9 = *(int *)(param_2 + 0x1300);
  }
  else {
    if (param_2 == 0) goto LAB_06388a70;
LAB_0637c5c2:
    if (param_3 == (undefined8 *)0x0) goto LAB_06388a80;
LAB_0637c5cb:
    iVar9 = *(int *)(param_2 + 0x1300);
  }
  if (iVar9 == 0) {
    _nv020158rm(0);
  }
  if (param_4 == 0) {
    if (param_5 == (int *)0x0) {
      _nv020158rm(0);
    }
    *param_5 = 0x9a3c90;
    *(undefined1 *)((long)param_5 + 0xd) = 0;
    param_5[4] = 0x9a3c98;
    *(undefined1 *)((long)param_5 + 0x1d) = 0;
    param_5[8] = 0x132180;
    *(undefined1 *)((long)param_5 + 0x2d) = 0;
    param_5[0xc] = 0x132860;
    *(undefined1 *)((long)param_5 + 0x3d) = 0;
    param_5[0x10] = 0x132800;
    *(undefined1 *)((long)param_5 + 0x4d) = 0;
    param_5[0x14] = 0x132804;
    *(undefined1 *)((long)param_5 + 0x5d) = 0;
    param_5[0x18] = 0x132810;
    *(undefined1 *)((long)param_5 + 0x6d) = 0;
    param_5[0x1c] = 0x132844;
    *(undefined1 *)((long)param_5 + 0x7d) = 0;
    param_5[0x20] = 0x132854;
    *(undefined1 *)((long)param_5 + 0x8d) = 0;
    param_5[0x24] = 0x137310;
    *(undefined1 *)((long)param_5 + 0x9d) = 0;
    param_5[0x28] = 0x137300;
    *(undefined1 *)((long)param_5 + 0xad) = 0;
    param_5[0x2c] = 0x1371d0;
    *(undefined1 *)((long)param_5 + 0xbd) = 0;
    param_5[0x30] = 0x137160;
    *(undefined1 *)((long)param_5 + 0xcd) = 0;
    param_5[0x34] = 0x137140;
    *(undefined1 *)((long)param_5 + 0xdd) = 0;
    param_5[0x38] = 0x137120;
    *(undefined1 *)((long)param_5 + 0xed) = 0;
    param_5[0x3c] = 0x1372c8;
    *(undefined1 *)((long)param_5 + 0xfd) = 0;
    param_5[0x40] = 0x1371c8;
    *(undefined1 *)((long)param_5 + 0x10d) = 0;
    param_5[0x44] = 0x137270;
    *(undefined1 *)((long)param_5 + 0x11d) = 0;
    param_5[0x48] = 0x137180;
    *(undefined1 *)((long)param_5 + 0x12d) = 0;
    param_5[0x4c] = 0x137284;
    *(undefined1 *)((long)param_5 + 0x13d) = 0;
    param_5[0x50] = 0x137194;
    *(undefined1 *)((long)param_5 + 0x14d) = 0;
    param_5[0x54] = 0x13714c;
    *(undefined1 *)((long)param_5 + 0x15d) = 0;
    param_5[0x58] = 0x13712c;
    *(undefined1 *)((long)param_5 + 0x16d) = 0;
    param_5[0x5c] = 0x137060;
    *(undefined1 *)((long)param_5 + 0x17d) = 0;
    param_5[0x60] = 0x137064;
    *(undefined1 *)((long)param_5 + 0x18d) = 0;
    param_5[100] = 0x137070;
    *(undefined1 *)((long)param_5 + 0x19d) = 0;
    param_5[0x68] = 0x137280;
    *(undefined1 *)((long)param_5 + 0x1ad) = 0;
    param_5[0x6c] = 0x137190;
    *(undefined1 *)((long)param_5 + 0x1bd) = 0;
    param_5[0x70] = 0x137334;
    *(undefined1 *)((long)param_5 + 0x1cd) = 0;
    param_5[0x74] = 0x137324;
    *(undefined1 *)((long)param_5 + 0x1dd) = 0;
    param_5[0x78] = 0x137100;
    *(undefined1 *)((long)param_5 + 0x1ed) = 0;
    param_5[0x7c] = 0x137110;
    *(undefined1 *)((long)param_5 + 0x1fd) = 0;
    param_5[0x80] = 0x13726c;
    *(undefined1 *)((long)param_5 + 0x20d) = 0;
    param_5[0x84] = 0x13717c;
    *(undefined1 *)((long)param_5 + 0x21d) = 0;
    param_5[0x88] = 0x13715c;
    *(undefined1 *)((long)param_5 + 0x22d) = 0;
    param_5[0x8c] = 0x13713c;
    *(undefined1 *)((long)param_5 + 0x23d) = 0;
    param_5[0x90] = 0x1370e0;
    *(undefined1 *)((long)param_5 + 0x24d) = 0;
    param_5[0x94] = 0x1370e4;
    *(undefined1 *)((long)param_5 + 0x25d) = 0;
    param_5[0x98] = 0x1370f0;
    *(undefined1 *)((long)param_5 + 0x26d) = 0;
    param_5[0x9c] = 0x13727c;
    *(undefined1 *)((long)param_5 + 0x27d) = 0;
    param_5[0xa0] = 0x13718c;
    *(undefined1 *)((long)param_5 + 0x28d) = 0;
    param_5[0xa4] = 0x1371d8;
    *(undefined1 *)((long)param_5 + 0x29d) = 0;
    param_5[0xa8] = 0x137168;
    *(undefined1 *)((long)param_5 + 0x2ad) = 0;
    param_5[0xac] = 0x137258;
    *(undefined1 *)((long)param_5 + 0x2bd) = 0;
    param_5[0xb0] = 0x137148;
    *(undefined1 *)((long)param_5 + 0x2cd) = 0;
    param_5[0xb4] = 0x137128;
    *(undefined1 *)((long)param_5 + 0x2dd) = 0;
    param_5[0xb8] = 0x137040;
    *(undefined1 *)((long)param_5 + 0x2ed) = 0;
    param_5[0xbc] = 0x137044;
    *(undefined1 *)((long)param_5 + 0x2fd) = 0;
    param_5[0xc0] = 0x137050;
    *(undefined1 *)((long)param_5 + 0x30d) = 0;
    param_5[0xc4] = 0x1372cc;
    *(undefined1 *)((long)param_5 + 0x31d) = 0;
    param_5[200] = 0x1371cc;
    *(undefined1 *)((long)param_5 + 0x32d) = 0;
    param_5[0xcc] = 0xeac4;
    *(undefined1 *)((long)param_5 + 0x33d) = 0;
    param_5[0xd0] = 0xeac0;
    *(undefined1 *)((long)param_5 + 0x34d) = 0;
    param_5[0xd4] = 0xebc4;
    *(undefined1 *)((long)param_5 + 0x35d) = 0;
    param_5[0xd8] = 0xe9e0;
    *(undefined1 *)((long)param_5 + 0x36d) = 0;
    param_5[0xdc] = 0xe9a0;
    *(undefined1 *)((long)param_5 + 0x37d) = 0;
    param_5[0xe0] = 0xeb80;
    *(undefined1 *)((long)param_5 + 0x38d) = 0;
    param_5[0xe4] = 0xeb8c;
    *(undefined1 *)((long)param_5 + 0x39d) = 0;
    param_5[0xe8] = 0xeb84;
    *(undefined1 *)((long)param_5 + 0x3ad) = 0;
    param_5[0xec] = 0xeb90;
    *(undefined1 *)((long)param_5 + 0x3bd) = 0;
    param_5[0xf0] = 0xe8c0;
    *(undefined1 *)((long)param_5 + 0x3cd) = 0;
    param_5[0xf4] = 0xe800;
    *(undefined1 *)((long)param_5 + 0x3dd) = 0;
    param_5[0xf8] = 0xe804;
    *(undefined1 *)((long)param_5 + 0x3ed) = 0;
    param_5[0xfc] = 0xe820;
    *(undefined1 *)((long)param_5 + 0x3fd) = 0;
    param_5[0x100] = 0xe824;
    *(undefined1 *)((long)param_5 + 0x40d) = 0;
    param_5[0x104] = 0xe8d0;
    *(undefined1 *)((long)param_5 + 0x41d) = 0;
    param_5[0x10c] = 0x137478;
    param_5[0x110] = 0x137474;
    param_5[0x114] = 0x13743c;
    param_5[0x118] = 0x137440;
    param_5[0x11c] = 0x137438;
    param_5[0x120] = 0x137434;
    param_5[0x124] = 0x8d214;
    param_5[0x128] = 0x8d218;
    lVar11 = *(long *)(param_1 + 0x1ec0);
    *(long *)(unaff_RBP + -0x68) = lVar11;
    (**(code **)(lVar11 + 0x8c0))(param_1,lVar11,unaff_RBP + -8);
    uVar16 = -*(ulong *)(unaff_RBP + -8) & *(ulong *)(unaff_RBP + -8);
    *(ulong *)(unaff_RBP + -8) =
         (ulong)((uint)((uVar16 & 0xaaaaaaaaaaaaaaaa) != 0) |
                 (uint)((uVar16 & 0xffffffff00000000) != 0) << 5 |
                 (uint)((uVar16 & 0xffff0000ffff0000) != 0) << 4 |
                 (uint)((uVar16 & 0xff00ff00ff00ff00) != 0) << 3 |
                 (uint)((uVar16 & 0xf0f0f0f0f0f0f0f0) != 0) << 2 |
                (uint)((uVar16 & 0xcccccccccccccccc) != 0) * 2);
    iVar9 = _nv044886rm(param_1,*(undefined8 *)(unaff_RBP + -0x68),(uint*)(unaff_RBP + -0xc));
    if (iVar9 == 0) {
      uVar15 = -*(uint *)(unaff_RBP + -0xc) & *(uint *)(unaff_RBP + -0xc);
      uVar19 = 0;
      if ((uVar15 & 0xffff0000) != 0) {
        uVar19 = 0x10;
      }
      uVar18 = 0;
      if ((uVar15 & 0xff00ff00) != 0) {
        uVar18 = 8;
      }
      uVar17 = 0;
      if ((uVar15 & 0xf0f0f0f0) != 0) {
        uVar17 = 4;
      }
      uVar10 = 0;
      if ((uVar15 & 0xcccccccc) != 0) {
        uVar10 = 2;
      }
      uVar10 = (uVar15 & 0xaaaaaaaa) != 0 | uVar19 | uVar18 | uVar17 | uVar10;
      iVar9 = param_5[8];
      *(uint *)(unaff_RBP + -0xc) = uVar10;
      if (iVar9 != 0x132180) {
        _nv020158rm(0);
        uVar10 = *(uint *)(unaff_RBP + -0xc);
      }
      param_5[8] = uVar10 * 0x100 + 0x130080;
      if (*param_5 != 0x9a3c90) {
        _nv020158rm(0);
      }
      iVar9 = *(int *)(unaff_RBP + -8) * 0x4000;
      *param_5 = iVar9 + 0x903c90;
      if (param_5[4] != 0x9a3c98) {
        _nv020158rm(0);
        iVar9 = *(int *)(unaff_RBP + -8) << 0xe;
      }
      param_5[4] = iVar9 + 0x903c98;
    }
    else {
      _nv047869rm(0xe02019b,&DAT_02780000);
      _nv046745rm(0x278);
    }
  }
}

static _Alignas(8) byte records[130*16],gpu[0x1ec8],clock[0x1304],memory[0x8c8];
static uint64_t hash=14695981039346656037ULL;
static void mix(uint v){for(uint i=0;i<4;i++){hash^=(v>>(8*i))&255;hash*=1099511628211ULL;}}
int main(void){uint cases=0;*(long*)(gpu+0x1ec0)=(long)memory;*(long*)(memory+0x8c0)=(long)engine_getter;*(uint*)(clock+0x1300)=1;
 for(uint ei=0;ei<66;ei++)for(uint pi=0;pi<34;pi++)for(uint failure=0;failure<2;failure++){
  uint seed=ei*131+pi*7+failure;diagnostics=0;fail_query=failure;
  engine_mask=ei==0?0:ei==65?~0ULL:1ULL<<(ei-1);partition_mask=pi==0?0:pi==33?~0U:1U<<(pi-1);
  for(uint i=0;i<130;i++){*(uint*)(records+i*16)=0x50000000+i;*(uint*)(records+i*16+4)=0x23456789^seed^i;*(uint*)(records+i*16+8)=0x87654321^i;*(uint*)(records+i*16+12)=0x89abcdef^(seed<<16)^i;}
  _nv020153rm((long)gpu,(long)clock,(undefined8*)memory,0,(int*)records);
  mix(diagnostics);for(uint i=0;i<130;i++)for(uint j=0;j<4;j++)mix(*(uint*)(records+i*16+j*4));cases++;
 }
 printf("%u %016lx\n",cases,(unsigned long)hash);return 0;
}
