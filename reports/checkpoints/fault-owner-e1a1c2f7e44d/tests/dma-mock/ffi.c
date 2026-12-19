#define NV_RS_DMA_HOST_FIXTURE
#include <stdatomic.h>
#define nv_rs_dma_context_close fixture_dma_context_close_inner
#include "../../kernel-open/nvidia/dma_adapter.c"
#undef nv_rs_dma_context_close
static unsigned fixture_close_failures;
int nv_rs_dma_context_close(struct nv_rs_dma_context *context)
{
    if (fixture_close_failures) { fixture_close_failures--; return -EBUSY; }
    return fixture_dma_context_close_inner(context);
}
void fixture_fail_context_closes(unsigned count){fixture_close_failures=count;}
void fixture_pci_remove(void *value){((struct nv_rs_pci*)value)->removed=true;}
static atomic_uint fixture_module_references;
static atomic_uint fixture_failed_module_gets;
bool nv_rs_gpu_module_get(void)
{
    if (atomic_load(&fixture_failed_module_gets)) {
        atomic_fetch_sub(&fixture_failed_module_gets,1);return false;
    }
    atomic_fetch_add(&fixture_module_references,1);return true;
}
void nv_rs_gpu_module_put(void){atomic_fetch_sub(&fixture_module_references,1);}
unsigned fixture_module_pins(void){return atomic_load(&fixture_module_references);}
void fixture_fail_module_gets(unsigned n){atomic_store(&fixture_failed_module_gets,n);}
void *fixture_pci_create(void){struct nv_rs_pci*p=calloc(1,sizeof(*p));if(!p)return NULL;p->refs=1;p->mask=DMA_BIT_MASK(40);p->dev.dma_mask=&p->mask;p->dev.coherent_dma_mask=p->mask;mock_pci=p;return p;}
int fixture_pci_close(void *value){struct nv_rs_pci*p=value;if(p->refs!=1||p->dma_users||mock_live_allocations)return -EBUSY;free(p);return 0;}
unsigned fixture_live_dma(void){return mock_live_allocations;}

unsigned fixture_full_barriers(void){return mock_full_barriers;}
/* MMIO dispatch mocks for GPU lifetime integration. Actual PCI adapter access
 * and removal serialization are exercised in the EDU guest instead. */
static unsigned fixture_register_calls;
static u32 fixture_register_value;
void fixture_register_reset(void){fixture_register_calls=0;fixture_register_value=0;}
unsigned fixture_register_accesses(void){return fixture_register_calls;}
int nv_rs_pci_read32(struct nv_rs_pci *p,u64 offset,u32 *value)
{
 fixture_register_calls++;
 if(p->removed)return -ENODEV;
 if(offset!=0x50)return -EINVAL;
 *value=fixture_register_value;return 0;
}
int nv_rs_pci_write32(struct nv_rs_pci *p,u64 offset,u32 value)
{
 fixture_register_calls++;
 if(p->removed)return -ENODEV;
 if(offset!=0x50)return -EINVAL;
 fixture_register_value=value;return 0;
}

/* Device producer model targets the last actual coherent allocation. The test
 * writes payload, then valid; it is not an independent fake Rust backing. */
int fixture_fault_produce(unsigned index, const u32 *packet)
{
 size_t offset=(size_t)index*32;
 if(!mock_last_cpu || offset>mock_last_bytes || mock_last_bytes-offset<32)return -EINVAL;
 memcpy((char*)mock_last_cpu+offset,packet,28);
 dma_wmb();
 WRITE_ONCE(*(u32*)((char*)mock_last_cpu+offset+28),packet[7]);
 return 0;
}
int fixture_fault_word(unsigned index, unsigned word, u32 *value)
{
 size_t offset=(size_t)index*32+(size_t)word*4;
 if(!mock_last_cpu || word>=8 || offset>mock_last_bytes || mock_last_bytes-offset<4)return -EINVAL;
 *value=READ_ONCE(*(u32*)((char*)mock_last_cpu+offset));return 0;
}
unsigned fixture_dma_acquires(void){return mock_cpu_barriers;}
unsigned fixture_dma_releases(void){return mock_device_barriers;}
