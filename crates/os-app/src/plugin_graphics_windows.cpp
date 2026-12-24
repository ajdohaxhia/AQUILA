/*
 * Copyright (C) 2026 Michael Lane
 * SPDX-License-Identifier: GPL-3.0-or-later
 * This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio
 */

#include <d3d11.h>

extern "C" void ml_prepare_plugin_graphics() {
    // Windows destroys DLLs in reverse initialization order. Keep the graphics
    // driver available while plug-ins release their last process-wide resources.
    static ID3D11Device* const device = [] {
        ID3D11Device* result = nullptr;
        D3D11CreateDevice(nullptr, D3D_DRIVER_TYPE_HARDWARE, nullptr, 0, nullptr, 0,
                          D3D11_SDK_VERSION, &result, nullptr, nullptr);
        return result;
    }();
    (void)device;
}
