// SPDX-License-Identifier: GPL-3.0-or-later
#include "ptformat/ptformat.h"
#include <iostream>
#include <iomanip>

// The headless child writes JSON. Escape control characters, quote and backslash.
static void quoted(const std::string& value) {
    std::cout << '"';
    for (unsigned char c : value) {
        if (c == '"' || c == 92) std::cout << char(92) << c;
        else if (c < 32) std::cout << char(92) << "u00" << std::hex << std::setw(2) << std::setfill('0') << unsigned(c) << std::dec;
        else std::cout << c;
    }
    std::cout << '"';
}
extern "C" int ml_read_pt(const char* path) {
    try {
        PTFFormat p;
        int status = p.load(path, 0);
        if (status || p.sessionrate() <= 0) return 1;
        std::cout << "{\"rate\":" << p.sessionrate() << ",\"regions\":[";
        bool first = true;
        for (bool midi : {false,true}) {
            for (const auto& t : midi ? p.miditracks() : p.tracks()) {
                const auto& r=t.reg;
                if (r.index == 65535) continue;
                if (!first) std::cout << ',';
                first = false;
                std::cout << "{\"midi\":" << (midi?"true":"false") << ",\"row\":" << t.index << ",\"track\":";
                quoted(t.name); std::cout << ",\"name\":"; quoted(r.name);
                std::cout << ",\"file\":"; quoted(r.wave.filename);
                std::cout << ",\"start\":" << r.startpos << ",\"length\":" << r.length << ",\"offset\":" << r.sampleoffset << ",\"notes\":[";
                bool first_note=true;
                for (const auto& n : r.midi) {
                    if (!first_note) std::cout << ',';
                    first_note=false;
                    std::cout << '[' << n.pos << ',' << n.length << ',' << unsigned(n.note) << ',' << unsigned(n.velocity) << ']';
                }
                std::cout << "]}";
            }
        }
        std::cout << "]}" << std::flush;
        return 0;
    } catch (...) { return 1; }
}
