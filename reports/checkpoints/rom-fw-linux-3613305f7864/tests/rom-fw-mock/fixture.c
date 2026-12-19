#define NV_RS_ROM_SOURCE_HOST_FIXTURE
#include "../dma-mock/rom_capture.c"
#define NV_RS_ROM_FW_HOST_FIXTURE
#define lookup rom_fw_lookup
#include "../../kernel-open/nvidia/rom_fw_adapter.c"
#undef lookup
_Static_assert(sizeof(struct nv_rs_rom_fw_spec)==40,"create layout");
_Static_assert(sizeof(struct nv_rs_rom_fw_info)==48,"info layout");
void fixture_fw_reset(void){assert(!fw_live_pages&&!fw_live_heap);fw_alloc_calls=fw_uc_calls=fw_wb_calls=fw_maps=fw_unmaps=fw_sync_cpu=fw_sync_device=fw_audits=0;fw_fail_pages=fw_fail_uc=fw_fail_wb=fw_fail_map=fw_fail_audit=fw_fail_heap=fw_bad_address=fw_fail_cpu_address=0;}
void fixture_fw_fail(unsigned stage,unsigned count){switch(stage){case 1:fw_fail_pages=count;break;case 2:fw_fail_uc=count;break;case 3:fw_fail_map=count;break;case 4:fw_fail_wb=count;break;case 5:fw_fail_audit=count;break;case 6:fw_fail_heap=count;break;case 7:fw_bad_address=count;break;default:assert(0);}}
unsigned fixture_fw_pages(void){return fw_live_pages;}
unsigned fixture_fw_heap(void){return fw_live_heap;}
unsigned fixture_fw_uc(void){return fw_uc_calls;}
unsigned fixture_fw_wb(void){return fw_wb_calls;}
unsigned fixture_fw_audits(void){return fw_audits;}
unsigned fixture_fw_sync_cpu(void){return fw_sync_cpu;}
unsigned fixture_fw_sync_device(void){return fw_sync_device;}
unsigned fixture_fw_unmaps(void){return fw_unmaps;}
unsigned fixture_fw_compare(const unsigned char*source,unsigned bytes){unsigned i;for(i=0;i<16;i++)if(fw_pages[i]){assert(fw_pages[i]->mapped&&!fw_pages[i]->cpu_owned);return !memcmp(source,fw_pages[i]->cpu,bytes);}return 0;}
unsigned fixture_fw_c_checks(void)
{
    struct nv_rs_pci*pci=fixture_pci_create();struct nv_rs_rom_fw*c=NULL;struct nv_rs_rom_fw_info info;
    struct nv_rs_rom_fw_spec spec={64,0,1,1,1,0,0};u64 token=0,cookie=0;unsigned checks=0;unsigned char data[64];memset(data,0x5a,sizeof(data));
    assert(nv_rs_rom_fw_create(pci,32,4096,&c)==0);checks++;
    spec.bytes=0;assert(nv_rs_rom_fw_desc_create(c,&spec,&token)==-EINVAL&&token==0);checks++;spec.bytes=64;
    spec.address_space=2;assert(nv_rs_rom_fw_desc_create(c,&spec,&token)==-EOPNOTSUPP);checks++;spec.address_space=1;
    assert(nv_rs_rom_fw_desc_create(c,&spec,&token)==0&&token);checks++;
    assert(nv_rs_rom_fw_tag(c,token,61)==0);checks++;
    assert(nv_rs_rom_fw_allocate(c,token)==0);checks++;
    assert(nv_rs_rom_fw_map(c,token,1,64,1,3,&cookie)==-EINVAL);checks++;
    assert(nv_rs_rom_fw_map(c,token,0,64,1,3,&cookie)==0&&cookie);checks++;
    assert(nv_rs_rom_fw_copy(c,token,cookie+1,data,64)==-EINVAL);checks++;
    assert(nv_rs_rom_fw_copy(c,token,cookie,data,64)==0);checks++;
    assert(nv_rs_rom_fw_info(c,token,&info)==-EINVAL);checks++;
    assert(nv_rs_rom_fw_free(c,token)==-EBUSY);checks++;
    assert(nv_rs_rom_fw_destroy(c,token)==-EBUSY);checks++;
    assert(nv_rs_rom_fw_close(c)==-EBUSY);checks++;
    assert(nv_rs_rom_fw_unmap(c,token,cookie+1)==-EINVAL);checks++;
    assert(nv_rs_rom_fw_unmap(c,token,cookie)==0);checks++;
    assert(nv_rs_rom_fw_info(c,token,&info)==0&&info.cpu_cache==1&&info.physically_contiguous==1&&info.tag==61&&info.copied==1);checks++;
    assert(fixture_fw_compare(data,64));checks++;
    assert(nv_rs_rom_fw_free(c,token)==0);checks++;
    assert(nv_rs_rom_fw_destroy(c,token)==0);checks++;
    assert(nv_rs_rom_fw_destroy(c,token)==-EINVAL);checks++;
    assert(nv_rs_rom_fw_desc_create(c,&spec,&token)==0);checks++;
    fw_bad_address=1;
    assert(nv_rs_rom_fw_allocate(c,token)==-ERANGE);checks++;
    assert(nv_rs_rom_fw_map(c,token,0,64,1,3,&cookie)==-EINVAL);checks++;
    assert(nv_rs_rom_fw_info(c,token,&info)==-EINVAL);checks++;
    assert(nv_rs_rom_fw_free(c,token)==0);checks++;
    assert(nv_rs_rom_fw_destroy(c,token)==0);checks++;
    fw_bad_address=0;
    {
        unsigned uc=fw_uc_calls,wb=fw_wb_calls;
        assert(nv_rs_rom_fw_desc_create(c,&spec,&token)==0);checks++;
        fw_fail_cpu_address=1;
        assert(nv_rs_rom_fw_allocate(c,token)==-ENOMEM && !fw_live_pages);checks++;
        assert(fw_uc_calls==uc && fw_wb_calls==wb);checks++;
        assert(nv_rs_rom_fw_map(c,token,0,64,1,3,&cookie)==-EINVAL);checks++;
        assert(nv_rs_rom_fw_free(c,token)==0);checks++;
        assert(nv_rs_rom_fw_destroy(c,token)==0);checks++;
    }
    assert(nv_rs_rom_fw_desc_create(c,&spec,&token)==0);checks++;
    assert(nv_rs_rom_fw_allocate(c,token)==0);checks++;
    assert(nv_rs_rom_fw_map(c,token,0,64,1,3,&cookie)==0);checks++;
    assert(nv_rs_rom_fw_copy(c,token,cookie,data,64)==0);checks++;
    assert(nv_rs_rom_fw_unmap(c,token,cookie)==0);checks++;
    pci->removed=true;assert(nv_rs_rom_fw_info(c,token,&info)==-ENODEV);checks++;
    assert(nv_rs_rom_fw_free(c,token)==0);checks++;
    assert(nv_rs_rom_fw_destroy(c,token)==0);checks++;
    assert(nv_rs_rom_fw_close(c)==0);checks++;
    assert(fixture_pci_close(pci)==0);checks++;return checks;
}
