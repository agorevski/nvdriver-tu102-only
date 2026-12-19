// SPDX-License-Identifier: GPL-2.0
/* Guest-only exercise of production Linux adapters, not an NVIDIA HAL. */
#include <linux/module.h>
#include <linux/pci.h>
#include <linux/completion.h>
#include <linux/delay.h>
#include <linux/jiffies.h>
#include <linux/iommu.h>
#include <linux/slab.h>
#include <linux/kthread.h>
#include "pci_adapter.h"
#include "dma_adapter.h"
#include "irq_adapter.h"
#include "thread_adapter.h"
#include "gpu_owner.h"
#include "event_work_adapter.h"
#include "system_memory_bridge.h"
#include "rom_fw_test.h"
#include "fault_word_test.h"
#include <asm/unaligned.h>
extern size_t vm_rust_backing_size(void);
extern size_t vm_rust_backing_align(void);
extern int vm_rust_backing(struct nv_rs_pci *, void *, size_t);
extern size_t vm_gpu_lease_size(void);
extern int vm_gpu_lease_acquire(void *, void *);
extern bool vm_gpu_lease_ready(void *);
extern void vm_gpu_lease_drop(void *);
extern size_t vm_gpu_registers_size(void);
extern int vm_gpu_registers_acquire(void *,void *);
extern int vm_gpu_registers_read(void *,u32,u32 *);
extern int vm_gpu_registers_write(void *,u32,u32);
extern void vm_gpu_registers_drop(void *);
extern size_t vm_gpu_locked_size(void);
extern int vm_gpu_locked_acquire(void *,void *);
extern int vm_gpu_locked_read(void *,u32,u32 *);
extern int vm_gpu_locked_write(void *,u32,u32);
extern void vm_gpu_locked_drop(void *);
extern int vm_gpu_waited_acquire(void *);
extern int vm_host_services(void);
extern int vm_thread_state(void);
extern int vm_rom_cpu_test(void);
extern int vm_nano_timer(void *);
extern int vm_os_event(void *);
extern size_t vm_nano_size(void);
extern int vm_nano_hold(void *,void *);
extern int vm_nano_removed(void *);
extern int vm_gpu_registry_probe(void *,struct nv_rs_gpu_key *,u32,u32,u32,u32,u64,u64);
extern int vm_gpu_registry_removed(const struct nv_rs_gpu_key *);
int vm_nano_call_irqoff(void *timer,int (*call)(void *))
{
 unsigned long flags;int result;
 local_irq_save(flags);result=call(timer);local_irq_restore(flags);
 return result;
}
extern int vm_host_irq_services(void);
extern void vm_gpu_fail_closes(unsigned int);
struct test_device {struct nv_rs_pci *pci;struct completion interrupt;bool producer_enabled;bool irq_thread_context_valid;};
extern int vm_native_memory(void *,struct nv_rs_pci *);
static unsigned int native_memory_checks,os_event_checks;
static unsigned int checks;
static unsigned int gpu_cleanup_retries;
static unsigned int gpu_register_checks;
static unsigned int gpu_operation_checks;
static unsigned int dma_poll_reads;
static unsigned int host_os_checks,host_irq_checks,thread_state_checks,nano_timer_checks,rom_cpu_checks,gpu_registry_checks,gpu_registry_cleanup_retries;
static bool passed;
static unsigned int irq_allowed = NV_RS_IRQ_MSI;
module_param(irq_allowed, uint, 0400);
#define CHECK(x) do { if (!(x)) panic("NV_RS_VM_FAIL line %d",__LINE__); checks++; } while(0)
#define REGISTER_CHECK(x) do { CHECK(x); gpu_register_checks++; } while(0)
#define OPERATION_CHECK(x) do { CHECK(x); gpu_operation_checks++; } while(0)
struct removal_work {struct nv_rs_gpu_owner *owner;struct completion done;};
struct acquisition_work {void *state;struct completion done;int result;};
static int acquire_owner_thread(void *opaque)
{
 struct acquisition_work *work=opaque;
 work->result=vm_gpu_waited_acquire(work->state);
 complete(&work->done);
 return 0;
}
static int remove_owner_thread(void *opaque)
{
 struct removal_work *work=opaque;
 nv_rs_gpu_owner_remove(work->owner);
 complete(&work->done);
 return 0;
}
static void gpu_lifetime(struct nv_rs_pci *pci)
{
 struct nv_rs_gpu_owner *owner;void *state,*lease,*sysmem,*registers,*locked,*rejected,*nano;unsigned int retry_before;u32 value;int nano_result;
 struct removal_work removal;struct task_struct *remover;unsigned long deadline,flags;int error;
 struct acquisition_work acquisition;struct task_struct *acquirer;
 struct nv_rs_gpu_owner *duplicate=NULL;struct nv_rs_gpu_key registry_key;int registry_result;unsigned int probe_retry_before;
 u32 initialized=0,request[12]={1,2,3,0x3e};u8 params[128]={0};
 struct nv_rs_sysmem_config config={1,2,3,32,4096,U64_MAX,4096,4096,0,0,0,0};
 /* Synthetic identity tests Rust lifetime policy on EDU, not NVIDIA support.
  * This preparation does not issue GPU register writes or publish readiness. */
 struct nv_rs_probe_info info={0x10de,0x1db5,0x10de,0,0x140000a1,0,0x14000000};
 CHECK(!nv_rs_gpu_owner_queue_init());
 CHECK(nv_rs_pci_get(pci));
 CHECK(!nv_rs_gpu_owner_create(pci,&info,&owner));
 CHECK(nv_rs_gpu_owner_pending()==1);
 state=nv_rs_gpu_owner_state(owner);
 CHECK(vm_gpu_lease_size()>0&&vm_gpu_lease_size()<1024);
 lease=kzalloc(vm_gpu_lease_size(),GFP_KERNEL);CHECK(lease!=NULL);
 CHECK(!vm_gpu_lease_acquire(state,lease));CHECK(!vm_gpu_lease_ready(lease));
 {
 struct pci_dev *pdev=to_pci_dev(nv_rs_pci_device(pci));
 registry_result=vm_gpu_registry_probe(lease,&registry_key,(u32)pci_domain_nr(pdev->bus),pdev->bus->number,PCI_SLOT(pdev->devfn),PCI_FUNC(pdev->devfn),pci_resource_start(pdev,0),pci_resource_len(pdev,0));CHECK(registry_result==14);gpu_registry_checks=registry_result;
 }
 native_memory_checks=vm_native_memory(lease,pci);CHECK(native_memory_checks==24);
 /* A failed duplicate probe must not consume the caller's existing PCI lease. */
 CHECK(nv_rs_pci_get(pci));
 probe_retry_before=nv_rs_gpu_owner_retries();vm_gpu_fail_closes(1);
 CHECK(nv_rs_gpu_owner_create(pci,&info,&duplicate)==-EEXIST);
 CHECK(duplicate==NULL);CHECK(nv_rs_gpu_owner_pending()==2);
 nv_rs_pci_put(pci); /* Failure returned our newly acquired caller reference. */
 deadline=jiffies+HZ;
 while(nv_rs_gpu_owner_pending()!=1 && time_before(jiffies,deadline))msleep(1);
 CHECK(nv_rs_gpu_owner_pending()==1);
 gpu_registry_cleanup_retries=nv_rs_gpu_owner_retries()-probe_retry_before;
 nano_result=vm_nano_timer(lease);CHECK(nano_result==23);nano_timer_checks=nano_result;
 os_event_checks=vm_os_event(lease);CHECK(os_event_checks==32);
 CHECK(vm_nano_size()>0 && vm_nano_size()<1024);
 nano=kzalloc(vm_nano_size(),GFP_KERNEL);CHECK(nano!=NULL);
 CHECK(!vm_nano_hold(lease,nano));
 REGISTER_CHECK(vm_gpu_registers_size()>0&&vm_gpu_registers_size()<1024);
 registers=kzalloc(vm_gpu_registers_size(),GFP_KERNEL);REGISTER_CHECK(registers!=NULL);
 REGISTER_CHECK(!vm_gpu_registers_acquire(lease,registers));
 /* Only EDU's documented value-inversion test register, never NVIDIA MMIO. */
 REGISTER_CHECK(!vm_gpu_registers_write(registers,4,0x01020304));
 REGISTER_CHECK(!vm_gpu_registers_read(registers,4,&value));REGISTER_CHECK(value==~0x01020304U);
 OPERATION_CHECK(vm_gpu_locked_size()>0&&vm_gpu_locked_size()<1024);
 locked=kzalloc(vm_gpu_locked_size(),GFP_KERNEL);OPERATION_CHECK(locked!=NULL);
 rejected=kzalloc(vm_gpu_locked_size(),GFP_KERNEL);OPERATION_CHECK(rejected!=NULL);
 OPERATION_CHECK(!vm_gpu_locked_acquire(lease,locked));
 OPERATION_CHECK(!vm_gpu_locked_write(locked,4,0x11223344));
 OPERATION_CHECK(!vm_gpu_locked_read(locked,4,&value));OPERATION_CHECK(value==~0x11223344U);
 local_irq_save(flags);error=vm_gpu_locked_acquire(lease,rejected);local_irq_restore(flags);
 OPERATION_CHECK(error==-EWOULDBLOCK);
 CHECK(nv_rs_gpu_close(state)==-EBUSY);
 CHECK(nv_rs_sysmem_state_size()>0&&nv_rs_sysmem_state_size()<65536);
 sysmem=kzalloc(nv_rs_sysmem_state_size(),GFP_KERNEL);CHECK(sysmem!=NULL);
 CHECK(IS_ALIGNED((unsigned long)sysmem,nv_rs_sysmem_state_align()));
 CHECK(!nv_rs_sysmem_prepare(pci,state,&config,sysmem,&initialized));CHECK(initialized==1);
 /* NVOS64: params pointer16, rights pointer24, paramsSize32, status40. */
 put_unaligned_le64((u64)params,&request[4]);request[8]=128;
 CHECK(nv_rs_sysmem_allocate(sysmem,request,48,params,128)==0x40);CHECK(request[10]==0x40);
 acquisition.state=state;acquisition.result=999;init_completion(&acquisition.done);
 acquirer=kthread_create(acquire_owner_thread,&acquisition,"nv_rs_acquire_test");OPERATION_CHECK(!IS_ERR(acquirer));
 get_task_struct(acquirer);wake_up_process(acquirer);
 deadline=jiffies+HZ;
 while(nv_rs_gpu_owner_waiters(owner)!=1&&time_before(jiffies,deadline))msleep(1);
 OPERATION_CHECK(nv_rs_gpu_owner_waiters(owner)==1);
 OPERATION_CHECK(!completion_done(&acquisition.done));
 removal.owner=owner;init_completion(&removal.done);
 remover=kthread_create(remove_owner_thread,&removal,"nv_rs_remove_test");OPERATION_CHECK(!IS_ERR(remover));
 get_task_struct(remover);wake_up_process(remover);
 deadline=jiffies+HZ;
 while(nv_rs_gpu_owner_waiters(owner)!=2&&time_before(jiffies,deadline))msleep(1);
 OPERATION_CHECK(nv_rs_gpu_owner_waiters(owner)==2);
 OPERATION_CHECK(!completion_done(&removal.done));
 OPERATION_CHECK(vm_gpu_locked_acquire(lease,rejected)==-ENODEV);
 OPERATION_CHECK(vm_gpu_locked_read(locked,4,&value)==-ENODEV);
 REGISTER_CHECK(vm_gpu_registers_read(registers,4,&value)==-ENODEV);
 REGISTER_CHECK(vm_gpu_registers_write(registers,4,0)==-ENODEV);
 /* Prove the Rust removed gate, before C PCI removal has blocked access. */
 REGISTER_CHECK(!nv_rs_pci_read32(pci,0,&value));
 vm_gpu_locked_drop(locked);kfree(locked);kfree(rejected);
 OPERATION_CHECK(wait_for_completion_timeout(&removal.done,HZ)!=0);
 OPERATION_CHECK(!kthread_stop(remover));put_task_struct(remover);
 OPERATION_CHECK(wait_for_completion_timeout(&acquisition.done,HZ)!=0);
 OPERATION_CHECK(acquisition.result==-ENODEV);
 OPERATION_CHECK(!kthread_stop(acquirer));put_task_struct(acquirer);
 OPERATION_CHECK(nv_rs_pci_read32(pci,0,&value)==-ENODEV);
 registry_result=vm_gpu_registry_removed(&registry_key);CHECK(registry_result==2);gpu_registry_checks+=registry_result;
 CHECK(nv_rs_gpu_owner_pending()==1);CHECK(!vm_gpu_lease_ready(lease));
 CHECK(nv_rs_gpu_close(state)==-EBUSY);
 CHECK(nv_rs_sysmem_allocate(sysmem,request,48,params,128)==0x40);
 CHECK(!nv_rs_sysmem_close(sysmem));kfree(sysmem);
 retry_before=nv_rs_gpu_owner_retries();vm_gpu_fail_closes(1);
 vm_gpu_lease_drop(lease);kfree(lease); /* Register owner still retains state. */
 REGISTER_CHECK(nv_rs_gpu_owner_pending()==1);
 REGISTER_CHECK(nv_rs_gpu_owner_retries()==retry_before);
 vm_gpu_registers_drop(registers);kfree(registers); /* Nano owner still pins GPU storage. */
 CHECK(nv_rs_gpu_owner_pending()==1);
 CHECK(nv_rs_gpu_owner_retries()==retry_before);
 nano_result=vm_nano_removed(nano);CHECK(nano_result==6);nano_timer_checks+=nano_result;kfree(nano);
 CHECK(nv_rs_gpu_owner_retries()>retry_before);
 /* Deliberately destroy without polling the pending retry first. Shutdown
  * must wait for delayed-timer owners and then join their finishing worker. */
 nv_rs_gpu_owner_queue_destroy();
 CHECK(nv_rs_gpu_owner_pending()==0);
 gpu_cleanup_retries=nv_rs_gpu_owner_retries()-retry_before;
}
static int mask(void *opaque)
{
 struct test_device *t=opaque;u32 busy,pending;int e;
 e=nv_rs_pci_read32(t->pci,0x98,&busy);if(e)return e;
 if(busy&1)return -EBUSY; /* All EDU producers belong to this test thread. */
 WRITE_ONCE(t->producer_enabled,false);
 e=nv_rs_pci_read32(t->pci,0x24,&pending);if(e)return e;
 return nv_rs_pci_write32(t->pci,0x64,pending);
}
static int unmask(void *opaque){struct test_device *t=opaque;WRITE_ONCE(t->producer_enabled,true);return 0;}
static unsigned int top(void *opaque,unsigned int vector)
{
 struct test_device*t=opaque;u32 pending;struct nv_rs_thread_context context;
 if(vector||nv_rs_pci_read32_irq(t->pci,0x24,&pending)||!pending)return NV_RS_IRQ_NONE;
 if(nv_rs_pci_write32_irq(t->pci,0x64,pending))return NV_RS_IRQ_NONE;
 WRITE_ONCE(t->irq_thread_context_valid,
     !nv_rs_thread_current(&context) && context.thread_id==0 && context.in_interrupt==1);
 if(vm_host_irq_services()!=4)panic("NV_RS_VM_FAIL host OS IRQ services");
 host_irq_checks+=4;
 complete(&t->interrupt);return NV_RS_IRQ_HANDLED;
}
static void thread(void *opaque,unsigned int vector){(void)opaque;(void)vector;}
static void transfer(struct test_device*t,u64 source,u64 destination,u32 bytes,u32 command)
{
 unsigned long deadline=jiffies+3*HZ;u32 busy;int error;
 CHECK(READ_ONCE(t->producer_enabled));reinit_completion(&t->interrupt);
 CHECK(!nv_rs_pci_write32(t->pci,0x80,(u32)source));CHECK(!nv_rs_pci_write32(t->pci,0x84,(u32)(source>>32)));
 CHECK(!nv_rs_pci_write32(t->pci,0x88,(u32)destination));CHECK(!nv_rs_pci_write32(t->pci,0x8c,(u32)(destination>>32)));
 CHECK(!nv_rs_pci_write32(t->pci,0x90,bytes));CHECK(!nv_rs_pci_write32(t->pci,0x94,0));
 CHECK(!nv_rs_pci_write32(t->pci,0x98,command|4));
 /* Check every read, count the assertion once per transfer. Poll iterations
  * depend on scheduling and are separate evidence rather than test coverage. */
 do {error=nv_rs_pci_read32(t->pci,0x98,&busy);if(error)panic("NV_RS_VM_FAIL DMA status read");dma_poll_reads++;if(!(busy&1))break;msleep(5);}while(time_before(jiffies,deadline));
 CHECK(!error);
 CHECK(!(busy&1));CHECK(wait_for_completion_timeout(&t->interrupt,HZ)!=0);
}
static int probe(struct pci_dev*pdev,const struct pci_device_id*id)
{
 struct test_device t;struct nv_rs_dma_context*dma;struct nv_rs_dma_backing b;struct nv_rs_dma_mapping m;struct nv_rs_irq*irq;
 void *rust_storage; size_t rust_size; int rust_checks;
 struct nv_rs_vm_fw_result fw;struct nv_rs_vm_fw_pending fw_pending;
 struct nv_rs_vm_fault_words fault_words;
 struct nv_rs_irq_ops ops={mask,unmask,top,thread};u8 data[64],result[64];u32 value;unsigned int i,mode;bool translated;struct iommu_domain *domain;(void)id;
 memset(&t,0,sizeof(t));init_completion(&t.interrupt);CHECK(!nv_rs_pci_open(pdev,&t.pci));
 CHECK(!nv_rs_pci_read32(t.pci,0,&value));CHECK((value&0xff)==0xed);
 CHECK(!nv_rs_pci_write32(t.pci,4,0x12345678));CHECK(!nv_rs_pci_read32(t.pci,4,&value));CHECK(value==~0x12345678U);
 host_os_checks=vm_host_services();CHECK(host_os_checks==9);
 thread_state_checks=vm_thread_state();CHECK(thread_state_checks==12);
 rom_cpu_checks=vm_rom_cpu_test();CHECK(rom_cpu_checks==5);
 CHECK(!vm_rom_fw_test(t.pci,&fw));
 CHECK(!vm_fault_words_test(t.pci,&fault_words));
 rust_size=vm_rust_backing_size();CHECK(rust_size>0&&rust_size<65536);
 rust_storage=kzalloc(rust_size,GFP_KERNEL);CHECK(rust_storage!=NULL);
 CHECK(IS_ALIGNED((unsigned long)rust_storage,vm_rust_backing_align()));
 rust_checks=vm_rust_backing(t.pci,rust_storage,rust_size);CHECK(rust_checks>=35);kfree(rust_storage);
 CHECK(!nv_rs_dma_context_create(t.pci,32,&dma));CHECK(!nv_rs_dma_allocate(dma,4096,4096,&b));CHECK(!nv_rs_dma_map(dma,&b,&m));
 domain=iommu_get_domain_for_dev(&pdev->dev);translated=domain&&(domain->type==IOMMU_DOMAIN_DMA||domain->type==IOMMU_DOMAIN_DMA_FQ);
 CHECK(!nv_rs_pci_bus_master(t.pci,true));
 CHECK(!nv_rs_irq_prepare(t.pci,irq_allowed,1,&ops,&t,&irq));CHECK(nv_rs_irq_vectors(irq)==1);mode=nv_rs_irq_mode(irq);CHECK(mode==irq_allowed);CHECK(!nv_rs_irq_arm(irq));
 for(i=0;i<sizeof data;i++)data[i]=(u8)(i^0x5a);
 CHECK(!nv_rs_dma_write(dma,&b,0,data,sizeof data));CHECK(!nv_rs_dma_sync_device(dma,&b,&m,0,sizeof data));
 transfer(&t,m.address,0x40000,sizeof data,1);
 transfer(&t,0x40000,m.address+128,sizeof data,3);
 CHECK(!nv_rs_dma_sync_cpu(dma,&b,&m,128,sizeof result));CHECK(!nv_rs_dma_read(dma,&b,128,result,sizeof result));CHECK(!memcmp(data,result,sizeof data));
 CHECK(!nv_rs_irq_close(irq));CHECK(READ_ONCE(t.irq_thread_context_valid));CHECK(!nv_rs_pci_bus_master(t.pci,false));CHECK(!nv_rs_dma_unmap(dma,&b,&m));CHECK(!nv_rs_dma_release(dma,&b));CHECK(!nv_rs_dma_context_close(dma));
 CHECK(!vm_rom_fw_hold(t.pci,&fw_pending,&fw));
 gpu_lifetime(t.pci);
 CHECK(!vm_rom_fw_removed(&fw_pending,&fw));
 CHECK(!vm_fault_words_removed(&fault_words));
 CHECK(host_irq_checks>=8);
 nv_rs_pci_mark_removed(t.pci);nv_rs_pci_put(t.pci);passed=true;
 pr_info("NV_RS_VM_PASS {\"checks\":%u,\"rust_backing_checks\":%d,\"gpu_cleanup_retries\":%u,\"gpu_register_checks\":%u,\"gpu_operation_checks\":%u,\"dma_poll_reads\":%u,\"host_os_checks\":%u,\"host_irq_checks\":%u,\"thread_state_checks\":%u,\"nano_timer_checks\":%u,\"os_event_checks\":%u,\"gpu_registry_checks\":%u,\"native_memory_checks\":%u,\"gpu_registry_cleanup_retries\":%u,\"rom_cpu_checks\":%u,\"fault_word_checks\":%u,\"rom_fw_checks\":%u,\"rom_fw_uc_pages\":%u,\"rom_fw_cached_pages\":%u,\"rom_fw_wb_pages\":%u,\"rom_fw_wb_retries\":%u,\"rom_fw_dma_bytes\":%llu,\"rom_fw_removed\":%u,\"dma_roundtrip_bytes\":64,\"irq_mode\":%u,\"iommu_dma_domain\":%s,\"gpu_parity\":false}\n",checks,rust_checks,gpu_cleanup_retries,gpu_register_checks,gpu_operation_checks,dma_poll_reads,host_os_checks,host_irq_checks,thread_state_checks,nano_timer_checks,os_event_checks,gpu_registry_checks,native_memory_checks,gpu_registry_cleanup_retries,rom_cpu_checks,fault_words.checks,fw.checks,fw.uc_pages,fw.cached_pages,fw.wb_pages,fw.wb_retries,(unsigned long long)fw.dma_bytes,fw.removed,mode,translated?"true":"false");return 0;
}
static void remove_device(struct pci_dev*p){(void)p;}
static const struct pci_device_id ids[]={{PCI_DEVICE(0x1234,0x11e8)},{0}};
static struct pci_driver driver={.name="nvidia_rs",.id_table=ids,.probe=probe,.remove=remove_device};
static int __init start(void){int e=nv_rs_event_workqueue_init();if(e)return e;e=pci_register_driver(&driver);if(e){nv_rs_event_workqueue_destroy();return e;}if(!passed){pci_unregister_driver(&driver);nv_rs_event_workqueue_destroy();return -ENODEV;}return 0;}
static void __exit stop(void){pci_unregister_driver(&driver);nv_rs_event_workqueue_destroy();}
module_init(start);module_exit(stop);MODULE_LICENSE("GPL");MODULE_DESCRIPTION("Guest-only PCI/DMA/IRQ adapter validation on QEMU EDU");
