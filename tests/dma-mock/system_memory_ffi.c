#include "ffi.c"
unsigned fixture_alloc_calls(void) { return mock_alloc_calls; }
unsigned fixture_device_syncs(void) { return mock_device_barriers; }
unsigned fixture_cpu_syncs(void) { return mock_cpu_barriers; }
void fixture_fail_allocate(unsigned fail) { mock_alloc_failure = fail != 0; }
void fixture_remove_pci(void *value) { ((struct nv_rs_pci *)value)->removed = true; }
#ifdef NV_RS_SYSMEM_EXPORT_FIXTURE
#include "../../kernel-open/nvidia/system_memory_bridge.h"
_Static_assert(sizeof(struct nv_rs_sysmem_config)==64,"config layout");
_Static_assert(sizeof(struct nv_rs_sysmem_info)==48,"info layout");
static void put32(unsigned char *p, unsigned offset, u32 value) { memcpy(p + offset, &value, 4); }
static void put64(unsigned char *p, unsigned offset, u64 value) { memcpy(p + offset, &value, 8); }
static u32 get32(const unsigned char *p, unsigned offset) { u32 value; memcpy(&value,p+offset,4); return value; }
unsigned fixture_sysmem_exports(void *pci, void *gpu, unsigned ready)
{
    unsigned checks = 0, before = mock_alloc_calls;
    u32 initialized = 99;
    unsigned char request[48] = {0}, params[128] = {0};
    struct nv_rs_sysmem_info info;
    struct nv_rs_sysmem_config config = {1,2,3,32,65536,65535,4096,4096,0,1,0,0};
    void *owner = calloc(1,nv_rs_sysmem_state_size());
    void *pin = calloc(1,nv_rs_sysmem_pin_size());
    void *pin2 = calloc(1,nv_rs_sysmem_pin_size());
    assert(owner && pin && pin2);
    assert((uintptr_t)owner % nv_rs_sysmem_state_align() == 0); checks++;
    assert((uintptr_t)pin % nv_rs_sysmem_pin_align() == 0); checks++;
    assert(nv_rs_sysmem_prepare(pci,NULL,&config,owner,&initialized)==-EINVAL && initialized==0); checks++;
    config.max_segment = 0;
    assert(nv_rs_sysmem_prepare(pci,gpu,&config,owner,&initialized)==-EINVAL && initialized==1); checks++;
    assert(nv_rs_sysmem_close(owner)==0); checks++;
    config.max_segment = 65536;
    assert(nv_rs_sysmem_prepare(pci,gpu,&config,owner,&initialized)==0 && initialized==1); checks++;
    put32(request,0,1);put32(request,4,2);put32(request,8,3);put32(request,12,0x3e);
    put64(request,16,1);put32(request,32,128); memset(request+44,0xa5,4);
    put32(params,0,1);put32(params,24,0x22000000);put64(params,64,4097);
    assert(nv_rs_sysmem_allocate(NULL,request,48,params,128)==0x1f); checks++;
    assert(nv_rs_sysmem_allocate(owner,request,47,params,128)==0x1f); checks++;
    put64(request,16,0);
    assert(nv_rs_sysmem_allocate(owner,request,48,params,128)==0x1f); checks++;
    put64(request,16,1);
    put32(request,0,99);
    assert(nv_rs_sysmem_allocate(owner,request,48,params,128)==0x23 && get32(request,40)==0x23); checks++;
    put32(request,0,1);
    assert(nv_rs_sysmem_allocate(owner,request,48,params,128)==(ready?0:0x40)); checks++;
    assert(get32(request,40)==(ready?0:0x40) && get32(request,44)==0xa5a5a5a5); checks++;
    if (!ready) {
        assert(mock_alloc_calls==before); checks++;
        assert(nv_rs_sysmem_info(owner,&info)==0x40); checks++;
    } else {
        assert(nv_rs_sysmem_info(owner,&info)==0); checks++;
        assert(info.root==1 && info.parent==2 && info.object==3 && info.size==8192 && info.limit==8191); checks++;
        assert(info.device_address && info.reserved==0); checks++;
        assert(nv_rs_sysmem_sync(owner,1,0,8192)==0); checks++;
        assert(nv_rs_sysmem_sync(owner,2,4096,4096)==0); checks++;
        assert(nv_rs_sysmem_sync(owner,3,0,8192)==0x1f); checks++;
        assert(nv_rs_sysmem_sync(owner,1,8192,1)==0x1f); checks++;
        assert(nv_rs_sysmem_pin(owner,1,pin)==0); checks++;
        assert(nv_rs_sysmem_pin(owner,2,pin2)==0); checks++;
        assert(nv_rs_sysmem_close(owner)==0x63); checks++;
        assert(nv_rs_sysmem_unpin(owner,pin)==0); checks++;
        assert(nv_rs_sysmem_unpin(owner,pin)==0x1f); checks++;
        assert(nv_rs_sysmem_unpin(owner,pin2)==0); checks++;
    }
    assert(nv_rs_sysmem_close(owner)==0); checks++;
    assert(nv_rs_sysmem_close(owner)==0x40); checks++;
    free(owner);free(pin);free(pin2);
    return checks;
}
#endif
