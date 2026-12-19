#include <stdbool.h>
#include <stdint.h>
#include <stddef.h>
#include <stdlib.h>
#include <assert.h>
static bool process=true;static uint32_t fail_at,calls,live;
bool nv_rs_clock_store_process_context(void){return process;}
void *nv_rs_clock_store_alloc(size_t bytes){assert(process);calls++;if(calls==fail_at)return NULL;void *p=calloc(1,bytes);if(p)live++;return p;}
int nv_rs_clock_store_free(void *p){if(!process)return -11;if(p){assert(live);live--;free(p);}return 0;}
void fixture_process(bool value){process=value;}
void fixture_failure(uint32_t value){fail_at=value;calls=0;}
uint32_t fixture_live(void){return live;}
