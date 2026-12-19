#define nv_rs_pci_read32 timer_base_read32
#define nv_rs_pci_write32 timer_base_write32
#include "ffi.c"
#undef nv_rs_pci_read32
#undef nv_rs_pci_write32
static u32 control;
static unsigned reads, writes, failed_write;
static u32 offsets[2],values[2];
void fixture_timer_reset(unsigned fail,u32 ctrl)
{ reads=writes=0;failed_write=fail;control=ctrl;memset(offsets,0,sizeof(offsets));memset(values,0,sizeof(values)); }
unsigned fixture_timer_accesses(void) {return reads+writes;}
u32 fixture_timer_offset(unsigned i) {assert(i<2);return offsets[i];}
u32 fixture_timer_value(unsigned i) {assert(i<2);return values[i];}
void nv_rs_clock_system_time(u32 *seconds,u32 *microseconds) {*seconds=7;*microseconds=8;}
int nv_rs_pci_read32(struct nv_rs_pci *pci,u64 offset,u32 *value)
{ reads++;if(pci->removed)return -ENODEV;assert(offset==0x9430 || offset==0x9100 || offset==0x9140);*value=control;return 0; }
int nv_rs_pci_write32(struct nv_rs_pci *pci,u64 offset,u32 value)
{
    if(pci->removed)return -ENODEV;
    assert(writes<2);offsets[writes]=(u32)offset;values[writes]=value;writes++;
    if(writes==failed_write)return -EIO;
    if(offset==0x9140)control=value;
    return 0;
}
