#include "ffi.c"
static pthread_mutex_t registry_lock=PTHREAD_MUTEX_INITIALIZER;
unsigned long nv_rs_gpu_registry_lock(void)
{ assert(!pthread_mutex_lock(&registry_lock));return 0; }
void nv_rs_gpu_registry_unlock(unsigned long flags)
{ assert(!flags);assert(!pthread_mutex_unlock(&registry_lock)); }
