#define NV_RS_PCI_HOST_FIXTURE
#define NV_RS_PCI_MOCK_MMIO_DWORDS (0x10b000/4)
#include "../../kernel-open/nvidia/pci_adapter.c"
static struct pci_driver own_driver={"nvidia_rs"},foreign_driver={"other"};
static struct pci_dev owner,target;
void *nv_rs_fixture_owner(void)
{
 assert(allocations==0);
 owner=(struct pci_dev){.driver=&own_driver,.vendor=0x10de,.class=0x030200,.references=1,.start=0x100000,.length=sizeof mmio,.flags=IORESOURCE_MEM};
 target=(struct pci_dev){.driver=&foreign_driver,.domain=INT_MAX,.bus=255,.slot=31,.function=7,.references=1};
 fail_at=0;lookup_calls=0;lookup_gets=0;lookup_puts=0;mmio_reads=0;mmio_writes=0;config_reads=0;config_read_error=0;memset(config_space,0,sizeof config_space);
 lookup_device=&target;current=&owner;(void)current;return &owner;
}
void nv_rs_fixture_command_read_error(int error) { owner.command_read_error = error; }
bool nv_rs_fixture_bus_master_enabled(void) { return owner.master; }
unsigned int nv_rs_fixture_bus_master_clears(void) { return owner.master_clears; }
u32 nv_rs_fixture_queries(void){return lookup_calls;}
bool nv_rs_fixture_balanced(void){return target.references==1&&lookup_gets==lookup_puts;}
bool nv_rs_fixture_clean(void){return !allocations&&owner.references==1&&!owner.enables&&!owner.region&&!owner.mappings;}
bool nv_rs_fixture_no_access(void){return !mmio_reads&&!mmio_writes&&!target.enables&&!target.region&&!target.mappings&&!target.master&&target.driver==&foreign_driver;}
void nv_rs_fixture_disconnect_target(void){target.disconnected=true;}

void nv_rs_fixture_config(u32 offset,u32 value,int error){assert(offset<=0xffc&&!(offset&3));config_space[offset/4]=value;config_read_error=error;}
u32 nv_rs_fixture_config_reads(void){return config_reads;}
void nv_rs_fixture_set_pending(u32 value){mmio[0x9100/4]=value;}
u32 nv_rs_fixture_pending(void){return mmio[0x9100/4];}
void nv_rs_fixture_set_timer(u32 lo,u32 hi)
{
 mmio[0x9400/4]=lo;
 mmio[0x9410/4]=hi;
}
u32 nv_rs_fixture_alarm(void){return mmio[0x9420/4];}
u32 nv_rs_fixture_countdown(void){return mmio[0x9428/4];}
u32 nv_rs_fixture_reads(void){return mmio_reads;}
u32 nv_rs_fixture_writes(void){return mmio_writes;}
u32 nv_rs_fixture_lock_state(struct nv_rs_pci *p)
{
 return (p->timer_irq.held ? 1 : 0) | (p->fifo_irq.held ? 2 : 0) |
        (p->fifo_context_irq.held ? 4 : 0);
}
u32 nv_rs_fixture_context_word(u32 offset)
{
 assert(offset==0x2270||offset==0x2274);
 return mmio[offset/4];
}
void nv_rs_fixture_pmu_mutex_setup(void)
{
 mmio[0x10a5a0/4]=0;
 mmio[0x10a488/4]=0x42;
 mmio[0x10a48c/4]=0xbacd0099;
}
u32 nv_rs_fixture_pmu_mutex_owner(void){return mmio[0x10a5a0/4];}
u32 nv_rs_fixture_pmu_return_id(void){return mmio[0x10a48c/4];}
bool nv_rs_clock_store_process_context(void){return true;}
void *nv_rs_clock_store_alloc(size_t bytes){return kzalloc(bytes,GFP_KERNEL);}
int nv_rs_clock_store_free(void *data){kfree(data);return 0;}

