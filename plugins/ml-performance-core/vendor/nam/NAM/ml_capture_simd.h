#pragma once

#ifdef ML_NAM_AVX2_CONV
namespace nam::ml_capture_simd
{
extern const bool available;
}

extern "C" void ml_nam_conv3_avx2(const float* const inputs[3], const float* const weights[3],
                                  float* output, int frames, int channels);
extern "C" void ml_nam_project_avx2(const float* input, int in_channels, int in_stride, const float* weights,
                                    float* output, int out_channels, int frames);
extern "C" void ml_nam_tanh_avx2(float* data, long count);
#endif
