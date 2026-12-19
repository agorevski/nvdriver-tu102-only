/* Register/device-memory model only. Never accesses a physical GPU. */
static bool fixture_vram_enabled,fixture_vram_scrub;
static u32 fixture_vram_window,fixture_vram_wpr_selector,fixture_vram_vpr_selector;
static unsigned fixture_vram_calls,fixture_vram_fail_at;
static unsigned char fixture_vram_bytes[8*1024*1024];
void fixture_vram_enable(bool scrub)
{
 fixture_vram_enabled=true;fixture_vram_scrub=scrub;
 fixture_vram_window=0xa0000070;fixture_vram_wpr_selector=5;fixture_vram_vpr_selector=7;
 fixture_vram_calls=fixture_vram_fail_at=0;memset(fixture_vram_bytes,0xab,sizeof(fixture_vram_bytes));
}
void fixture_vram_disable(void){fixture_vram_enabled=false;}
void fixture_vram_fail(unsigned n){fixture_vram_fail_at=n?fixture_vram_calls+n:0;}
u32 fixture_vram_window_value(void){return fixture_vram_window;}
u32 fixture_vram_word(u64 physical){u32 value;assert(physical+4<=sizeof(fixture_vram_bytes));memcpy(&value,fixture_vram_bytes+physical,4);return value;}
static int fixture_vram_read(u64 offset,u32 *value)
{
 assert(fixture_fault_size_held);fixture_vram_calls++;
 if(fixture_vram_fail_at==fixture_vram_calls)return -EIO;
 switch(offset){
 case 0x100ce0:*value=0x80;return 0; /*8MiB*/
 case 0x12006c:*value=2;return 0;
 case 0x1700:*value=fixture_vram_window;return 0;
 case 0x100cd0:*value=fixture_vram_vpr_selector|(fixture_vram_scrub?16:0);return 0;
 case 0x100cd4:
  switch(fixture_vram_wpr_selector){case 2:*value=0x1000;break;case 3:*value=0x1200;break;case 4:*value=0x3000;break;default:*value=0;break;}
  *value|=fixture_vram_wpr_selector;return 0;
 }
 if(offset>=0x700000&&offset<0x800000){u64 physical=((u64)(fixture_vram_window&0xffffff)<<16)+(offset-0x700000);if(physical+4>sizeof(fixture_vram_bytes))return -EINVAL;memcpy(value,fixture_vram_bytes+physical,4);return 0;}
 return -EINVAL;
}
static int fixture_vram_write(u64 offset,u32 value)
{
 assert(fixture_fault_size_held);fixture_vram_calls++;
 switch(offset){
 case 0x1700:fixture_vram_window=value;break;
 case 0x100cd0:fixture_vram_vpr_selector=value&15;break;
 case 0x100cd4:fixture_vram_wpr_selector=value&15;break;
 default:
  if(offset>=0x700000&&offset<0x800000){u64 physical=((u64)(fixture_vram_window&0xffffff)<<16)+(offset-0x700000);if(physical+4>sizeof(fixture_vram_bytes))return -EINVAL;memcpy(fixture_vram_bytes+physical,&value,4);}
  else return -EINVAL;
 }
 return fixture_vram_fail_at==fixture_vram_calls?-EIO:0;
}
