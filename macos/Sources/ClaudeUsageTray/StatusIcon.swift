import AppKit

/// Menu bar icon: two rounded bars, 5h on top and 7d below, filled in Claude's terracotta.
enum StatusIcon {
    static let terracotta = NSColor(srgbRed: 0xD9 / 255, green: 0x77 / 255, blue: 0x57 / 255, alpha: 1)

    static func image(fiveHour: Double, week: Double) -> NSImage {
        let size = NSSize(width: 22, height: 16)
        // The handler runs at draw time, so labelColor follows the menu bar appearance.
        let image = NSImage(size: size, flipped: false) { rect in
            let barHeight: CGFloat = 6
            for (fraction, y) in [(fiveHour, rect.height - barHeight - 1), (week, CGFloat(1))] {
                let track = NSRect(x: 0, y: y, width: rect.width, height: barHeight)
                let path = NSBezierPath(roundedRect: track, xRadius: 3, yRadius: 3)
                NSColor.labelColor.withAlphaComponent(0.25).setFill()
                path.fill()

                let clamped = min(max(fraction, 0), 1)
                guard clamped > 0 else { continue }
                NSGraphicsContext.saveGraphicsState()
                path.addClip()
                terracotta.setFill()
                NSRect(x: 0, y: y, width: max(rect.width * clamped, 3), height: barHeight).fill()
                NSGraphicsContext.restoreGraphicsState()
            }
            return true
        }
        image.isTemplate = false
        return image
    }
}
