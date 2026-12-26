// Prints chrome.csv with Govi's own code. To run it again, with reference/govi in place:
//
//   { echo 'import Foundation'
//     sed -n '/BEGIN CHROME MATH/,/END CHROME MATH/p' \
//       reference/govi/app/macos/Sources/Features/Terminal/GoviAppearance.swift
//     cat crates/warsha-core/tests/data/chrome.swift; } > main.swift
//   swiftc main.swift -o chrome && ./chrome > crates/warsha-core/tests/data/chrome.csv

// Govi's own test colours, then its nine presets.
var cases: [(UInt32, UInt32)] = [
    (0xffffff, 0x222222), (0x121212, 0xeeeeee), (0xf0d9ee, 0xaca0ac), (0xff00ff, 0x00ff00),
    (0x777777, 0x787878), (0x0000ff, 0x000099),
    (0xffffff, 0x292929), (0x1b1b1b, 0xd8dce3), (0x0b0d12, 0xcbd5e6), (0x101a13, 0xbbd4b8),
    (0x2e3440, 0xd8dee9), (0x1a1b26, 0xc0caf5), (0x211c19, 0xe5d9cb), (0xfafbfc, 0x303846),
    (0xf7f3e9, 0x494338),
]
// Then arbitrary ones, always the same.
var seed: UInt32 = 1
func next() -> UInt32 {
    seed = seed &* 1_664_525 &+ 1_013_904_223
    return seed >> 8
}
for _ in 0..<30 { cases.append((next(), next())) }

func hex(_ value: UInt32) -> String { String(format: "%06x", value) }
print("background,text,mode,high_contrast,dark,canvas,surface,foreground,secondary,separator,hover,selection")
for (background, text) in cases {
    for mode in ["follow", "light", "dark"] {
        for increased in [false, true] {
            let p = GoviChromePalette(background: background, text: text, mode: mode, increased: increased)
            let colors = [p.canvas, p.surface, p.foreground, p.secondary, p.separator, p.hover, p.selection]
            print(([hex(background), hex(text), mode, "\(increased)", "\(p.dark)"] + colors.map(hex)).joined(separator: ","))
        }
    }
}
