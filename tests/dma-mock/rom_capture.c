#define nv_rs_pci_read32 fixture_old_read32
#include "ffi.c"
#undef nv_rs_pci_read32
static unsigned buffers, reads, fail_read, fail_alloc, valid_image;
#ifdef NV_RS_ROM_SOURCE_HOST_FIXTURE
static unsigned source_value, source_error, source_reads;
static size_t source_last_allocation;
static unsigned source_allocation_calls;
void fixture_rom_source(unsigned value,unsigned error) {source_value=value;source_error=error;source_reads=0;}
unsigned fixture_rom_source_reads(void) {return source_reads;}
#endif
#ifdef NV_RS_ROM_SOURCE_HOST_FIXTURE
static unsigned char image[0x80000];
static unsigned prom_mode;
void fixture_rom_prom_mode(unsigned enabled) {prom_mode=enabled;}
unsigned fixture_rom_allocation_calls(void) {return source_allocation_calls;}
void fixture_rom_nvgi(void)
{
    u32 value;memmove(image+16,image,512);memset(image,0,16);
    value=0x4947564e;memcpy(image,&value,4);value=0x80100;memcpy(image+4,&value,4);
    value=16;memcpy(image+12,&value,4);
}
#else
static unsigned char image[4096];
#endif
static void *rom_alloc(size_t bytes)
{
    void *p;
#ifdef NV_RS_ROM_SOURCE_HOST_FIXTURE
    source_last_allocation=bytes;source_allocation_calls++;
#endif
    if (fail_alloc) return NULL;
    p = calloc(1, bytes);
    if (p) buffers++;
    return p;
}
static void rom_free(void *p) { if (p) { assert(buffers); buffers--; } free(p); }
#define NV_RS_ROM_HOST_FIXTURE
#define calloc(count, bytes) rom_alloc(bytes)
#define free(p) rom_free(p)
#include "../../kernel-open/nvidia/rom_buffer.c"
#undef calloc
#undef free
#ifdef NV_RS_ROM_SOURCE_HOST_FIXTURE
unsigned fixture_rom_allocation_bounds(void)
{
    unsigned before=source_allocation_calls;
    assert(!buffers);fail_alloc=1;
    assert(!nv_rs_rom_buffer_alloc(0xffffffffULL));
    assert(source_allocation_calls==before+1&&source_last_allocation==0xffffffffULL);
    assert(!nv_rs_rom_buffer_alloc(0x100000000ULL));
    assert(source_allocation_calls==before+1);
    assert(!nv_rs_rom_buffer_alloc(0));
    assert(source_allocation_calls==before+1);
    fail_alloc=0;return 3;
}
#endif
void fixture_rom_reset(unsigned failure, unsigned allocation_failure)
{ assert(!buffers); reads=0; fail_read=failure; fail_alloc=allocation_failure; valid_image=0; }
void fixture_rom_valid_image(void)
{
    u32 value; unsigned sum=0, i;
    memset(image,0,sizeof(image));image[0]=0x55;image[1]=0xaa;image[0x18]=0x40;
    value=0x52494350;memcpy(image+0x40,&value,4);
    value=0x1db510de;memcpy(image+0x44,&value,4);
    image[0x4f]=3;image[0x50]=1;image[0x55]=0x80;
    image[0x80]=0xff;image[0x81]=0xb8;image[0x82]='B';image[0x83]='I';image[0x84]='T';
    image[0x88]=12;image[0x89]=8;image[0x8a]=2;
    for(i=0x80;i<0x8b;i++)sum+=image[i];
    image[0x8b]=(unsigned char)-sum;sum=0;
    image[0x8c]='B';image[0x8d]=1;image[0x8e]=22;value=0x100;memcpy(image+0x90,&value,4);
    image[0x94]='i';image[0x95]=1;image[0x96]=11;value=0x180;memcpy(image+0x98,&value,4);
    value=0x12340001;memcpy(image+0x100,&value,4);value=0x12340002;memcpy(image+0x180,&value,4);
    image[0x1a0]=0x40;image[0x1a1]=23;image[0x1a2]=5;image[0x1a3]=8;
    value=0x4edcbdcb;memcpy(image+0x1a6,&value,4);
    image[0x36]=0xa0;image[0x37]=1;
    for(i=0;i<511;i++)sum+=image[i];
    image[511]=(unsigned char)-sum;valid_image=1;
}
void fixture_rom_transform_image(void)
{
    unsigned i;u32 value;unsigned char *table;
    for(i=0;i<sizeof(image);i++)image[i]=(unsigned char)(i*5+17);
    image[2]=3;image[0x18]=0x40;image[0x19]=0;
    value=0x52494350;memcpy(image+0x40,&value,4);image[0x50]=3;image[0x51]=0;
    memcpy(image+128,(unsigned char[]){0xff,0xb8,'B','I','T',0,0,0,12,8,1,0},12);
    memcpy(image+140,(unsigned char[]){'B',2,28,0},4);value=256;memcpy(image+144,&value,4);
    image[282]=0;image[283]=4;
    memset(image+1024,0,16);table=image+1040;
    memcpy(table,(unsigned char[]){1,13,0,1,3,0},6);memset(table+6,0,14);
    value=5;memcpy(table+10,&value,4);table[14]=2;
    memcpy(table+20,(unsigned char[]){32,3,0xde,0xad,0xbe},5);
    valid_image=2;
}
unsigned fixture_rom_buffers(void) { return buffers; }
unsigned fixture_rom_reads(void) { return reads; }
int nv_rs_pci_read32(struct nv_rs_pci *pci, u64 offset, u32 *value)
{
#ifdef NV_RS_FIFO_INIT_HOST_FIXTURE
    extern int fixture_fifo_read(void *, u64, u32 *);
    int fifo_result=fixture_fifo_read(pci,offset,value);
    if(fifo_result != -ENOSYS)return fifo_result;
#endif
#ifdef NV_RS_ROM_SOURCE_HOST_FIXTURE
    if(offset==0x1580) {
        source_reads++;
        if(pci->removed)return -ENODEV;
        if(source_error)return -EIO;
        *value=source_value;return 0;
    }
#endif
    reads++;
#ifdef NV_RS_ROM_SOURCE_HOST_FIXTURE
    if(prom_mode) {
        if(pci->removed)return -ENODEV;
        if(reads==fail_read)return -EIO;
        assert(offset>=0x300000 && offset<=0x37fffc && !(offset&3));
        memcpy(value,image+offset-0x300000,4);return 0;
    }
#endif
    if (pci->removed) return -ENODEV;
    if (reads==fail_read) return -EIO;
    assert(offset==0x300000+4*(reads-1));
    if(valid_image) { assert(offset>=0x300000 && offset<(valid_image==1?0x300200:0x301000));memcpy(value,image+offset-0x300000,4); }
    else *value=(u32)offset ^ 0x12345678;
    return 0;
}
