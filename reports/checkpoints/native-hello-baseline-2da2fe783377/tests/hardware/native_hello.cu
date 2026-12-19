// Native sm_70 acceptance workload. No printf, PTX JIT, or CUDA runtime calls.
extern "C" __global__ void native_hello(unsigned int *output,
                                      unsigned int seed,
                                      unsigned int count)
{
    unsigned int i = blockIdx.x * blockDim.x + threadIdx.x;
    if (i < count)
        output[i] = seed ^ (i * 0x9e3779b9u);
}
