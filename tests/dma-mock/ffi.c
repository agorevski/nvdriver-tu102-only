#define NV_RS_DMA_HOST_FIXTURE
#include <stdatomic.h>
#define nv_rs_dma_context_close fixture_dma_context_close_inner
#define nv_rs_pci_is_removed fixture_pci_is_removed
#define nv_rs_pci_put fixture_pci_put
#include "../../kernel-open/nvidia/dma_adapter.c"
#undef nv_rs_dma_context_close
#undef nv_rs_pci_is_removed
#undef nv_rs_pci_put

bool nv_rs_pci_is_removed(struct nv_rs_pci *pci) { return !pci || fixture_pci_is_removed(pci); }
void nv_rs_pci_put(struct nv_rs_pci *pci) { if (pci) fixture_pci_put(pci); }

int nv_rs_pci_bus_master(struct nv_rs_pci *pci, bool enabled)
{
    if (nv_rs_pci_is_removed(pci))
        return -ENODEV;
    pci->bus_master = enabled;
    return 0;
}
static unsigned fixture_close_failures;
int nv_rs_dma_context_close(struct nv_rs_dma_context *context)
{
    if (fixture_close_failures) { fixture_close_failures--; return -EBUSY; }
    return fixture_dma_context_close_inner(context);
}
void fixture_fail_context_closes(unsigned count){fixture_close_failures=count;}
void fixture_pci_remove(void *value){((struct nv_rs_pci*)value)->removed=true;}
int nv_rs_pci_drain_removed_dma(struct nv_rs_pci *pci)
{
    return pci->removed ? 0 : -EBUSY;
}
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
bool nv_rs_is_runtime_kthread(void){return false;}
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
/* No PCI Device Serial Number capability in the fixture; pci_get_dsn() returns 0 in that case. */
u64 nv_rs_pci_dsn(struct nv_rs_pci *p){(void)p;return 0;}
bool nv_rs_pci_is_suspend_dma_revoked(struct nv_rs_pci *p){(void)p;return false;}
u64 nv_rs_pci_suspend_dma_gen(struct nv_rs_pci *p){(void)p;return 0;}
int nv_rs_pci_bus_master_disable_for_gen(struct nv_rs_pci *p,u64 generation)
{
 return generation ? -ESTALE : mock_pci_quiesce_dma(p);
}
int nv_rs_pci_read32(struct nv_rs_pci *p,u64 offset,u32 *value)
{
 fixture_register_calls++;
 if(p->removed)return -ENODEV;
 if(offset==0x88004){*value=p->bus_master ? 4 : 0;return 0;}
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
int nv_rs_pci_write32_unless_suspend_revoked(struct nv_rs_pci *p,u64 offset,u32 value)
{
 if(!p || (offset & 3))return -EINVAL;
 if(p->removed)return -ENODEV;
 if(nv_rs_pci_is_suspend_dma_revoked(p))return -EIO;
 return nv_rs_pci_write32(p,offset,value);
}

void *nv_rs_clock_store_alloc(size_t bytes){return calloc(1,bytes);}
int nv_rs_clock_store_free(void *p){free(p);return 0;}
bool nv_rs_clock_store_process_context(void){return true;}

