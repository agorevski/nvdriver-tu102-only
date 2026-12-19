/* Literal inferred original021074/021109/021101 reset algorithm.
 * 580.178.04 RM SHA2565269a23ffba19a17fe16f076463e7ad4151254659441d1711bee6c6221ff6f4b.
 * Harness: normalized local RBP frame, explicit register-proven RDI arguments,
 * synthetic owned pools/nodes/objects; callbacks record identity and optionally
 * replace current pool. No real callback body, machine code, or hardware runs. */
#include <stdint.h>
#include <stdbool.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
typedef uint32_t uint,undefined4;typedef uint64_t ulong,undefined8;
typedef uint8_t byte,undefined1;typedef void code();
static long lRam00000000000008a0;
static void _nv020158rm(){abort();}
/* Inferred Ghidra 12.2 pseudocode; not original source.
 * input_sha256: 5269a23ffba19a17fe16f076463e7ad4151254659441d1711bee6c6221ff6f4b
 * entry: 063480f0 name: _nv021109rm
 * per_function_timeout_seconds: 60
 */


void _nv021109rm(int *param_1)

{
  int *piVar1;
  
  if (param_1 == (int *)0x0) {
    _nv020158rm(0);
  }
  piVar1 = param_1 + 0x208;
  do {
    if (*param_1 != 0) {
      *(undefined1 *)(param_1 + 3) = 1;
    }
    param_1 = param_1 + 4;
  } while (piVar1 != param_1);
  return;
}


/* Inferred Ghidra 12.2 pseudocode; not original source.
 * input_sha256: 5269a23ffba19a17fe16f076463e7ad4151254659441d1711bee6c6221ff6f4b
 * entry: 06346970 name: _nv021101rm
 * per_function_timeout_seconds: 60
 */


/* WARNING: Function: __x86_indirect_thunk_rax replaced with injection: x86_indirect_thunk_rax */

void _nv021101rm(long param_1,undefined4 param_2)

{
  long lVar1;
  byte bVar2;
  code *pcVar3;
  uint uVar4;
  ulong uVar5;
  _Alignas(8) byte frame[32]={0};
  long unaff_RBP=(long)(frame+16);
  long lVar6;
  int iVar7;
  ulong uVar8;
  
  *(undefined4 *)(unaff_RBP + -4) = param_2;
  if (param_1 == 0) {
    _nv020158rm(0);
    lVar6 = lRam00000000000008a0;
  }
  else {
    lVar6 = *(long *)(param_1 + 0x8a0);
  }
  if (lVar6 == 0) {
    _nv020158rm(0);
    lVar6 = *(long *)(param_1 + 0x8a0);
  }
  bVar2 = *(byte *)(lVar6 + 0x2a490);
  if ((byte)*(uint *)(unaff_RBP + -4) < bVar2) {
    uVar4 = bVar2 - 1 & 0xff;
    uVar5 = (ulong)uVar4;
    iVar7 = uVar4 - 1;
    *(uint *)(unaff_RBP + -8) = iVar7 - ((uint)bVar2 + ~*(uint *)(unaff_RBP + -4) & 0xff);
    do {
      uVar8 = 0;
      do {
        lVar1 = *(long *)(lVar6 + 8 + (uVar8 + 0xb6a + uVar5 * 0xa6e) * 8);
        if (lVar1 != 0) {
          lVar6 = *(long *)(lVar1 + 8);
          if (lVar6 == 0) {
            _nv020158rm();
            lVar6 = *(long *)(lVar1 + 8);
            if (lVar6 != 0) goto LAB_063469e0;
            _nv020158rm();
            pcVar3 = *(code **)(*(long *)(lVar1 + 8) + 8);
          }
          else {
LAB_063469e0:
            pcVar3 = *(code **)(lVar6 + 8);
          }
          if (pcVar3 == (code *)0x0) {
            _nv020158rm(0);
            pcVar3 = *(code **)(*(long *)(lVar1 + 8) + 8);
          }
          (*pcVar3)(lVar6);
          *(byte *)(lVar1 + 0x28) = *(byte *)(lVar1 + 0x28) & 0xfe;
          lVar6 = *(long *)(param_1 + 0x8a0);
        }
        uVar4 = (int)uVar8 + 1;
        uVar8 = (ulong)uVar4;
      } while (uVar4 != 0x25);
      uVar5 = (ulong)iVar7;
      if (*(int *)(unaff_RBP + -8) == iVar7) goto LAB_06346a72;
      iVar7 = iVar7 + -1;
    } while( true );
  }
LAB_06346a8b:
  if (bVar2 == 0) {
    *(undefined1 *)(lVar6 + 0x2a490) = 1;
    lVar6 = *(long *)(param_1 + 0x8a0);
  }
  *(undefined8 *)(lVar6 + 0x820) = 0;
  *(undefined8 *)(*(long *)(param_1 + 0x8a0) + 0x828) = 0;
  return;
LAB_06346a72:
  *(undefined1 *)(lVar6 + 0x2a490) = *(undefined1 *)(unaff_RBP + -4);
  lVar6 = *(long *)(param_1 + 0x8a0);
  bVar2 = *(byte *)(lVar6 + 0x2a490);
  goto LAB_06346a8b;
}


/* Inferred Ghidra 12.2 pseudocode; not original source.
 * input_sha256: 5269a23ffba19a17fe16f076463e7ad4151254659441d1711bee6c6221ff6f4b
 * entry: 06346b00 name: _nv021074rm
 * per_function_timeout_seconds: 60
 */


void _nv021074rm(long param_1,long param_2)

{
  if (param_1 == 0) {
    _nv020158rm();
  }
  if (param_2 == 0) {
    _nv020158rm(0);
  }
  if (*(long *)(param_2 + 0x8a0) == 0) {
    return;
  }
  _nv021109rm(*(int **)(param_2 + 0x8a0));
  _nv021101rm(param_2,0);
  return;
}




static uint lookups,registry_reads,factory_calls,seed_value,registry_fail,parent_mode;
static _Alignas(8) byte pool[0x2a498],owner[0x14a8],gpu[0x1f78],parent[0x190b],nodes[296][0x30],objects[296][0x10];
struct resource {uint kind,pad;long object;struct resource *next;};static struct resource resources[2];
static uint64_t hash=14695981039346656037ULL;
static void mix(uint v){for(uint i=0;i<4;i++){hash^=(v>>(8*i))&255;hash*=1099511628211ULL;}}
static void callback(long object){mix(*(uint*)object);}
static void _nv047868rm(uint x,...){(void)x;}static void _nv047869rm(uint x,...){(void)x;abort();}
static long _nv029329rm(struct resource *r,uint kind){lookups++;while(r){if(r->kind==kind)return r->object;r=r->next;}return 0;}
static int _nv049786rm(long ignored,const char *name,uint *out){(void)ignored;if(strcmp(name,"RmClk2Enable"))abort();registry_reads++;if(registry_fail)return 0x51;*out=seed_value*0x9e3779b9U^0xa5a55a5a;return 0;}
static void populate(uint level){for(uint slot=0;slot<37;slot++){uint i=level*37+slot;*(long*)(pool+0x5b58+level*0x5370+slot*8)=seed_value==0||(i*13+seed_value*7)%5<2?(long)nodes[i]:0;}}
static void level_factory(long g,long c,long base,long previous,long p){
 if(g!=(long)gpu||c!=(long)owner||p!=(long)pool)abort();uint i=factory_calls++;
 if(base!=(long)(pool+0x910+i*0x5370)||previous!=(i?base-0x5370:0))abort();populate(i);
}
static int DAT_04d81000,DAT_01d71000,DAT_02181220,DAT_018c4400;
/* Inferred Ghidra 12.2 pseudocode; not original source.
 * input_sha256: 5269a23ffba19a17fe16f076463e7ad4151254659441d1711bee6c6221ff6f4b
 * entry: 062f77c0 name: _nv020198rm
 * per_function_timeout_seconds: 60
 */


undefined8 _nv020198rm(undefined8 param_1,uint param_2)

{
  undefined8 uVar1;
  
  if (0xf0000000 < param_2) {
    _nv047869rm(0xe22393e,&DAT_04d81000,param_2);
    return 0;
  }
  uVar1 = 5;
  if (((((((param_2 != 0x10) && (uVar1 = 6, param_2 != 0x20)) && (uVar1 = 7, param_2 != 0x40)) &&
        ((uVar1 = 0xd, param_2 != 0x1000 && (uVar1 = 1, param_2 != 1)))) &&
       (uVar1 = 0x15, param_2 != 0x2000)) &&
      (((((uVar1 = 0xe, param_2 != 0x4000 && (uVar1 = 2, param_2 != 2)) &&
         ((uVar1 = 0xf, param_2 != 0x8000 &&
          (((uVar1 = 3, param_2 != 4 && (uVar1 = 0x10, param_2 != 0x10000)) &&
           (uVar1 = 4, param_2 != 8)))))) &&
        (((uVar1 = 0x12, param_2 != 0x40000 && (uVar1 = 0x14, param_2 != 0x100000)) &&
         ((uVar1 = 0x1a, param_2 != 0x200000 &&
          ((((uVar1 = 0xc, param_2 != 0x800 && (uVar1 = 0x11, param_2 != 0x20000)) &&
            ((uVar1 = 0x1f, param_2 != 0x4000000 &&
             (((uVar1 = 0x20, param_2 != 0x8000000 && (uVar1 = 0x21, param_2 != 0x10000000)) &&
              (uVar1 = 0x22, param_2 != 0x20000000)))))) &&
           ((uVar1 = 0x23, param_2 != 0x40000000 && (uVar1 = 0x24, param_2 != 0x80000000))))))))))
       && (uVar1 = 0x13, param_2 != 0x80000)))) &&
     (((uVar1 = 8, param_2 != 0x80 && (uVar1 = 9, param_2 != 0x100)) &&
      (uVar1 = 10, param_2 != 0x200)))) {
    if (param_2 == 0x400) {
      uVar1 = 0xb;
    }
    else if (param_2 == 0x400000) {
      uVar1 = 0x16;
    }
    else if (param_2 == 0x800000) {
      uVar1 = 0x17;
    }
    else if (param_2 == 0x1000000) {
      uVar1 = 0x18;
    }
    else {
      uVar1 = 0;
      if (param_2 == 0x2000000) {
        uVar1 = 0x19;
      }
    }
  }
  return uVar1;
}


/* Inferred Ghidra 12.2 pseudocode; not original source.
 * input_sha256: 5269a23ffba19a17fe16f076463e7ad4151254659441d1711bee6c6221ff6f4b
 * entry: 06346210 name: _nv020155rm
 * per_function_timeout_seconds: 60
 */


/* WARNING: Function: __x86_indirect_thunk_rax replaced with injection: x86_indirect_thunk_rax */
/* WARNING: Function: __x86_indirect_thunk_r10 replaced with injection: x86_indirect_thunk_r10 */

void _nv020155rm(long param_1,long param_2)

{
  undefined8 uVar1;
  ulong uVar2;
  int iVar3;
  uint uVar4;
  long lVar5;
  ulong uVar6;
  uint uVar7;
  long lVar8;
  _Alignas(8) byte frame[64]={0};
  long unaff_RBP=(long)(frame+48);
  long *plVar9;
  long lVar10;
  long lVar11;
  
  plVar9 = (long *)(unaff_RBP + -0x20);
  if (param_1 == 0) {
    _nv020158rm(0);
  }
  if (param_2 == 0) {
    _nv020158rm(0);
  }
  if (*(long *)(param_2 + 0x8a0) == 0) {
    uVar1 = *(undefined8 *)(param_2 + 0x800);
    *(undefined8 *)(unaff_RBP + -0x18) = *(undefined8 *)(param_1 + 0x1f70);
    lVar5 = _nv029329rm((struct resource*)uVar1,0x200);
    *plVar9 = lVar5 + 0x2a490;
    lVar10 = lVar5 + 0x910;
    lVar11 = 0;
    do {
      lVar8 = lVar10;
      (**(code **)(param_2 + 0x140))(param_1,param_2,lVar8,lVar11,lVar5);
      lVar10 = lVar8 + 0x5370;
      lVar11 = lVar8;
    } while (*plVar9 != lVar8 + 0x5370);
    iVar3 = _nv049786rm(param_1,"RmClk2Enable",(uint*)(unaff_RBP + -4));
    if (iVar3 == 0) {
      _nv047868rm(0xe2f7019,&DAT_01d71000,*(undefined4 *)(unaff_RBP + -4));
      uVar4 = *(uint *)(unaff_RBP + -4);
    }
    else {
      *(undefined4 *)(unaff_RBP + -4) = 0xffffffff;
      uVar4 = 0xffffffff;
    }
    if ((*(long *)(unaff_RBP + -0x18) == 0) ||
       (*(char *)(*(long *)(unaff_RBP + -0x18) + 0x190a) != '\0')) {
      uVar4 = uVar4 & 0xffffffbf;
      *(uint *)(unaff_RBP + -4) = uVar4;
    }
    uVar7 = 0;
    while( true ) {
      if ((((~uVar4 >> (uVar7 & 0x1f) & 1) != 0) &&
          (uVar6 = _nv020198rm(param_2,1 << ((byte)uVar7 & 0x1f)), (uint)uVar6 < 0x25)) &&
         (uVar2 = *(ulong *)(param_2 + 0x1498), (uVar2 >> (uVar6 & 0x3f) & 1) == 0)) {
        lVar10 = lVar5 + (uVar6 & 0xffffffff) * 8;
        if (*(long *)(lVar10 + 0x5b58) != 0) {
          uVar1 = *(undefined8 *)(param_2 + 0x14a0);
          *plVar9 = lVar10;
          _nv047868rm(0xe2f7019,&DAT_02181220,uVar6 & 0xffffffff,uVar2,uVar1);
          lVar10 = *plVar9;
        }
        *(undefined8 *)(lVar10 + 0x5b58) = 0;
        *(undefined8 *)(lVar10 + 0xaec8) = 0;
        *(undefined8 *)(lVar10 + 0x10238) = 0;
        *(undefined8 *)(lVar10 + 0x155a8) = 0;
        *(undefined8 *)(lVar10 + 0x1a918) = 0;
        *(undefined8 *)(lVar10 + 0x1fc88) = 0;
        *(undefined8 *)(lVar10 + 0x24ff8) = 0;
        *(undefined8 *)(lVar10 + 0x2a368) = 0;
      }
      if (uVar7 == 0x1f) break;
      uVar7 = uVar7 + 1;
      uVar4 = *(uint *)(unaff_RBP + -4);
    }
    *(undefined1 *)(lVar5 + 0x2a490) = 8;
    *(long *)(param_2 + 0x8a0) = lVar5;
  }
  else {
    _nv047868rm(0xe2f7019,&DAT_018c4400,param_2,*(long *)(param_2 + 0x8a0));
  }
  (**(code **)(param_2 + 0x218))(param_1,param_2);
  return;
}


int main(void){uint cases=0;
 for(uint existing=0;existing<2;existing++)for(uint pm=0;pm<3;pm++)for(uint rf=0;rf<2;rf++)for(uint seed=0;seed<128;seed++){
  memset(pool,0,sizeof(pool));memset(owner,0,sizeof(owner));memset(gpu,0,sizeof(gpu));memset(parent,0,sizeof(parent));memset(nodes,0,sizeof(nodes));memset(objects,0,sizeof(objects));
  seed_value=seed;registry_fail=rf;parent_mode=pm;lookups=registry_reads=factory_calls=0;
  resources[0]=(struct resource){1,0,0,resources+1};resources[1]=(struct resource){0x200,0,(long)pool,0};
  *(long*)(owner+0x800)=(long)resources;*(long*)(owner+0x140)=(long)level_factory;*(long*)(owner+0x218)=(long)_nv021074rm;
  *(ulong*)(owner+0x1498)=((ulong)(seed*0x12345U)<<17)^0x0000000123456789ULL;
  *(long*)(gpu+0x1f70)=pm?(long)parent:0;parent[0x190a]=pm==2;
  for(uint i=0;i<130;i++){*(uint*)(pool+i*16)=i%4==(seed&3)?0:0x10203040+i;*(uint*)(pool+i*16+4)=0x23456789+i;*(uint*)(pool+i*16+8)=0x87654321^i;*(uint*)(pool+i*16+12)=0x89abcdef^(seed<<8)^i;}
  *(ulong*)(pool+0x820)=0x1122334455667788ULL;*(ulong*)(pool+0x828)=0xaabbccddeeff0011ULL;
  for(uint i=0;i<296;i++){*(uint*)objects[i]=i+1;*(long*)(objects[i]+8)=(long)callback;*(long*)(nodes[i]+8)=(long)objects[i];nodes[i][0x28]=0xa5^(byte)(i*3+seed);}
  if(existing){for(uint level=0;level<8;level++)populate(level);pool[0x2a490]=seed%9;*(long*)(owner+0x8a0)=(long)pool;}
  _nv020155rm((long)gpu,(long)owner);
  mix(lookups);mix(registry_reads);mix(factory_calls);mix(*(long*)(owner+0x8a0)==(long)pool);mix(pool[0x2a490]);
  for(uint i=0;i<130;i++)for(uint j=0;j<4;j++)mix(*(uint*)(pool+i*16+j*4));
  for(uint i=0;i<296;i++){mix(nodes[i][0x28]);uint level=i/37,slot=i%37;long p=*(long*)(pool+0x5b58+level*0x5370+slot*8);mix(p?i+1:0);}
  ulong v=*(ulong*)(pool+0x820);mix(v);mix(v>>32);v=*(ulong*)(pool+0x828);mix(v);mix(v>>32);cases++;
 }
 printf("%u %016lx\n",cases,(unsigned long)hash);return 0;
}
