#ifndef ROM_FW_MOCK_H
#define ROM_FW_MOCK_H
#include "../dma-mock/dma_mock.h"
typedef uint8_t u8;
#define PAGE_SHIFT 12
#define MAX_ORDER 11
#define LINUX_VERSION_CODE 0
#define KERNEL_VERSION(a, b, c) (((a) << 16) + ((b) << 8) + (c))
#define __GFP_ZERO 1
#define DMA_TO_DEVICE 1
struct page {void *cpu;size_t bytes;unsigned order;u64 pfn,dma;bool mapped,cpu_owned;u8 cache[128];};
static struct page *fw_pages[16];
static void *fw_heap[32];
static unsigned fw_live_pages,fw_live_heap,fw_alloc_calls,fw_uc_calls,fw_wb_calls,fw_maps,fw_unmaps,fw_sync_cpu,fw_sync_device,fw_audits;
static unsigned fw_fail_pages,fw_fail_uc,fw_fail_wb,fw_fail_map,fw_fail_audit,fw_fail_heap,fw_bad_address,fw_fail_cpu_address;
static inline unsigned get_order(u64 bytes){unsigned order=0;while((PAGE_SIZE<<order)<bytes)order++;return order;}
static inline struct page *alloc_pages(int flags,unsigned order){struct page*p;unsigned i;fw_alloc_calls++;if(fw_fail_pages){fw_fail_pages--;return NULL;}assert(flags&__GFP_ZERO);p=calloc(1,sizeof(*p));assert(p);p->bytes=PAGE_SIZE<<order;p->order=order;p->cpu=aligned_alloc(PAGE_SIZE,p->bytes);assert(p->cpu);memset(p->cpu,0,p->bytes);p->pfn=(0x100000+(u64)fw_alloc_calls*0x100000)>>PAGE_SHIFT;for(i=0;i<16&&fw_pages[i];i++){}assert(i<16);fw_pages[i]=p;fw_live_pages+=(1U<<order);return p;}
static inline void *page_address(struct page*p){if(fw_fail_cpu_address){fw_fail_cpu_address--;return NULL;}return p->cpu;}
static inline struct page *fw_by_cpu(unsigned long address){unsigned i;for(i=0;i<16;i++)if(fw_pages[i]&&(unsigned long)fw_pages[i]->cpu==address)return fw_pages[i];assert(!"unknown CPU mapping");return NULL;}
static inline struct page *fw_by_dma(u64 address){unsigned i;for(i=0;i<16;i++)if(fw_pages[i]&&fw_pages[i]->dma==address)return fw_pages[i];assert(!"unknown DMA mapping");return NULL;}
static inline int set_memory_uc(unsigned long address,int pages){struct page*p=fw_by_cpu(address);unsigned i;fw_uc_calls++;assert((size_t)pages==p->bytes/PAGE_SIZE);for(i=0;i<(unsigned)pages;i++)p->cache[i]=1;if(fw_fail_uc){fw_fail_uc--;p->cache[pages-1]=0;return -EIO;}return 0;}
static inline int set_memory_wb(unsigned long address,int pages){struct page*p=fw_by_cpu(address);fw_wb_calls++;assert((size_t)pages==p->bytes/PAGE_SIZE);if(fw_fail_wb){fw_fail_wb--;return -EIO;}memset(p->cache,0,sizeof(p->cache));return 0;}
static inline int rom_fw_mock_verify_pages(struct page*p,void*cpu,size_t bytes,u32 cache){unsigned i;fw_audits++;assert(p&&cpu==p->cpu&&bytes==p->bytes);if(fw_fail_audit){fw_fail_audit--;return -EIO;}for(i=0;i<bytes/PAGE_SIZE;i++)if(p->cache[i]!=cache)return -EIO;return 0;}
static inline dma_addr_t dma_map_page(struct device*dev,struct page*p,size_t off,size_t bytes,int direction){(void)dev;assert(!p->mapped&&off==0&&bytes==p->bytes&&direction==DMA_TO_DEVICE);fw_maps++;if(fw_fail_map){fw_fail_map--;return UINT64_MAX;}p->dma=fw_bad_address?(UINT64_C(1)<<40):p->pfn<<PAGE_SHIFT;p->mapped=true;return p->dma;}
static inline bool dma_mapping_error(struct device*d,dma_addr_t address){(void)d;return address==UINT64_MAX;}
static inline void dma_sync_single_for_cpu(struct device*d,dma_addr_t address,size_t bytes,int direction){struct page*p=fw_by_dma(address);(void)d;assert(p->mapped&&!p->cpu_owned&&bytes==p->bytes&&direction==DMA_TO_DEVICE);p->cpu_owned=true;fw_sync_cpu++;}
static inline void dma_sync_single_for_device(struct device*d,dma_addr_t address,size_t bytes,int direction){struct page*p=fw_by_dma(address);(void)d;assert(p->mapped&&p->cpu_owned&&bytes==p->bytes&&direction==DMA_TO_DEVICE);p->cpu_owned=false;fw_sync_device++;}
static inline void dma_unmap_page(struct device*d,dma_addr_t address,size_t bytes,int direction){struct page*p=fw_by_dma(address);(void)d;assert(p->mapped&&!p->cpu_owned&&bytes==p->bytes&&direction==DMA_TO_DEVICE);p->mapped=false;fw_unmaps++;}
static inline void __free_pages(struct page*p,unsigned order){unsigned i;assert(!p->mapped&&!p->cpu_owned&&p->order==order);for(i=0;i<p->bytes/PAGE_SIZE;i++)assert(p->cache[i]==0);for(i=0;i<16&&fw_pages[i]!=p;i++){}assert(i<16);fw_pages[i]=NULL;fw_live_pages-=(1U<<order);free(p->cpu);free(p);}
static inline void *fw_kzalloc(size_t bytes,int flags){void*p;unsigned i;(void)flags;if(fw_fail_heap){fw_fail_heap--;return NULL;}p=calloc(1,bytes);assert(p);for(i=0;i<32&&fw_heap[i];i++){}assert(i<32);fw_heap[i]=p;fw_live_heap++;return p;}
static inline void fw_kfree(void*p){unsigned i;if(!p)return;for(i=0;i<32&&fw_heap[i]!=p;i++){}assert(i<32);fw_heap[i]=NULL;fw_live_heap--;free(p);}
#define kzalloc fw_kzalloc
#define kfree fw_kfree
#endif
