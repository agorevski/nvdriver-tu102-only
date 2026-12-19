#include <stdbool.h>
static bool policy_process=true;
bool fixture_policy_process_context(void){return policy_process;}
#define nv_rs_clock_store_process_context fixture_policy_process_context
#define NV_RS_REGISTRY_FIXTURE
#include "../../kernel-open/nvidia/registry_adapter.c"
void fixture_native_registry_options(const char *options){registry_dwords=options;}
void fixture_native_registry_process(bool allowed){policy_process=allowed;}
