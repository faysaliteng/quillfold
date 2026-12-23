// Mouse and keyboard on a Mac, as from a person, and finding things in a window by the name that a screen reader says.
//   hands trusted | screen | frame PID | front PID | find PID NAME | tree PID | menu PID MENU ENTRY
//   hands move X Y | click X Y [right|double] | drag X1 Y1 X2 Y2 | wheel X Y LINES | key cmd+shift+a | type TEXT
import AppKit
import ApplicationServices

let CODES: [String: CGKeyCode] = [
    "a": 0, "s": 1, "d": 2, "f": 3, "h": 4, "g": 5, "z": 6, "x": 7, "c": 8, "v": 9, "b": 11, "q": 12, "w": 13, "e": 14, "r": 15, "y": 16, "t": 17,
    "1": 18, "2": 19, "3": 20, "4": 21, "6": 22, "5": 23, "=": 24, "9": 25, "7": 26, "-": 27, "8": 28, "0": 29, "o": 31, "u": 32, "i": 34, "p": 35,
    "l": 37, "j": 38, "k": 40, ";": 41, ",": 43, "/": 44, "n": 45, "m": 46, ".": 47, " ": 49, "enter": 36, "tab": 48, "space": 49, "backspace": 51, "esc": 53,
    "home": 115, "pageup": 116, "delete": 117, "end": 119, "pagedown": 121, "left": 123, "right": 124, "down": 125, "up": 126, "f5": 96,
]
let HELD: [String: (CGKeyCode, CGEventFlags)] = ["cmd": (55, .maskCommand), "shift": (56, .maskShift), "alt": (58, .maskAlternate), "ctrl": (59, .maskControl)]
let source = CGEventSource(stateID: .hidSystemState)

func fail(_ why: String) -> Never { FileHandle.standardError.write((why + "\n").data(using: .utf8)!); exit(1) }
func nap(_ ms: UInt32) { usleep(ms * 1000) }
func post(_ e: CGEvent?) { e?.post(tap: .cghidEventTap); nap(12) }
func press(_ code: CGKeyCode, _ flags: CGEventFlags) {
    for down in [true, false] {
        let e = CGEvent(keyboardEventSource: source, virtualKey: code, keyDown: down)
        e?.flags = flags
        post(e)
    }
}
func keys(_ all: String) {
    let parts = all.split(separator: "+").map(String.init)
    guard let last = parts.last, let code = CODES[last] else { fail("unknown key \(all)") }
    var flags: CGEventFlags = []
    let held = parts.dropLast().map { p -> (CGKeyCode, CGEventFlags) in guard let h = HELD[p] else { fail("unknown key \(p)") }; return h }
    for (c, f) in held { flags.insert(f); let e = CGEvent(keyboardEventSource: source, virtualKey: c, keyDown: true); e?.flags = flags; post(e) }
    press(code, flags)
    for (c, f) in held.reversed() { flags.remove(f); let e = CGEvent(keyboardEventSource: source, virtualKey: c, keyDown: false); e?.flags = flags; post(e) }
}
func write(_ text: String) {
    for ch in text {
        let low = String(ch).lowercased()
        if let code = CODES[low] {
            press(code, String(ch) == low ? [] : .maskShift)
        } else {
            for down in [true, false] {
                let e = CGEvent(keyboardEventSource: source, virtualKey: 0, keyDown: down)
                let u = Array(String(ch).utf16)
                e?.keyboardSetUnicodeString(stringLength: u.count, unicodeString: u)
                post(e)
            }
        }
        nap(15)
    }
}
func mouse(_ type: CGEventType, _ p: CGPoint, _ button: CGMouseButton = .left, _ count: Int64 = 1) {
    let e = CGEvent(mouseEventSource: source, mouseType: type, mouseCursorPosition: p, mouseButton: button)
    e?.setIntegerValueField(.mouseEventClickState, value: count)
    post(e)
}
func click(_ p: CGPoint, _ how: String) {
    mouse(.mouseMoved, p)
    nap(80)
    if how == "right" { mouse(.rightMouseDown, p, .right); nap(40); mouse(.rightMouseUp, p, .right); return }
    for n in 1...(how == "double" ? 2 : 1) { mouse(.leftMouseDown, p, .left, Int64(n)); nap(30); mouse(.leftMouseUp, p, .left, Int64(n)); nap(50) }
}
func drag(_ a: CGPoint, _ b: CGPoint) {
    mouse(.mouseMoved, a)
    nap(80)
    mouse(.leftMouseDown, a)
    nap(250)
    for k in 1...30 { let t = CGFloat(k) / 30; mouse(.leftMouseDragged, CGPoint(x: a.x + (b.x - a.x) * t, y: a.y + (b.y - a.y) * t)); nap(15) }
    nap(400)
    mouse(.leftMouseUp, b)
}
/// Lines above nought turn the wheel away from the person.
func wheel(_ p: CGPoint, _ lines: Int32) {
    mouse(.mouseMoved, p)
    nap(80)
    for _ in 0..<abs(lines) { post(CGEvent(scrollWheelEvent2Source: source, units: .line, wheelCount: 1, wheel1: lines.signum(), wheel2: 0, wheel3: 0)); nap(40) }
}

// ---- What a screen reader sees

func get(_ e: AXUIElement, _ name: String) -> AnyObject? { var v: AnyObject?; return AXUIElementCopyAttributeValue(e, name as CFString, &v) == .success ? v : nil }
func words(_ e: AXUIElement, _ name: String) -> String { (get(e, name) as? String) ?? "" }
func kids(_ e: AXUIElement) -> [AXUIElement] { (get(e, kAXChildrenAttribute) as? [AXUIElement]) ?? [] }
func rect(_ e: AXUIElement) -> CGRect? {
    guard let p = get(e, kAXPositionAttribute), let s = get(e, kAXSizeAttribute) else { return nil }
    var (at, size) = (CGPoint.zero, CGSize.zero)
    guard AXValueGetValue(p as! AXValue, .cgPoint, &at), AXValueGetValue(s as! AXValue, .cgSize, &size) else { return nil }
    return CGRect(origin: at, size: size)
}
func say(_ e: AXUIElement, _ names: [String]) {
    let r = rect(e) ?? .zero
    let on = (get(e, kAXEnabledAttribute) as? Bool) ?? true
    print("\(Int(r.minX))\t\(Int(r.minY))\t\(Int(r.width))\t\(Int(r.height))\t\(on ? 1 : 0)\t\(words(e, kAXRoleAttribute))\t\(names.joined(separator: " | ").replacingOccurrences(of: "\n", with: " "))")
}
func walk(_ e: AXUIElement, _ depth: Int, _ left: inout Int, _ found: (AXUIElement, [String]) -> Void) {
    left -= 1
    if left < 0 || depth > 60 { return }
    let names = [kAXTitleAttribute, kAXDescriptionAttribute, kAXValueAttribute].map { words(e, $0) }.filter { !$0.isEmpty }
    found(e, names)
    for k in kids(e) { walk(k, depth + 1, &left, found) }
}
func app(_ s: String) -> AXUIElement {
    guard let pid = pid_t(s) else { fail("no process \(s)") }
    let a = AXUIElementCreateApplication(pid)
    AXUIElementSetMessagingTimeout(a, 10)
    return a
}
func windows(_ s: String) -> [AXUIElement] { (get(app(s), kAXWindowsAttribute) as? [AXUIElement]) ?? [] }

let a = Array(CommandLine.arguments.dropFirst())
func number(_ i: Int) -> CGFloat { guard i < a.count, let v = Double(a[i]) else { fail("a number is missing: \(a)") }; return CGFloat(v) }
func point(_ i: Int) -> CGPoint { CGPoint(x: number(i), y: number(i + 1)) }
switch a.first {
case "trusted": print(AXIsProcessTrusted() ? 1 : 0, CGPreflightPostEventAccess() ? 1 : 0, CGPreflightScreenCaptureAccess() ? 1 : 0)
case "screen": print(Int(CGDisplayBounds(CGMainDisplayID()).width))
case "frame":
    // The desktop of Finder counts as a window too, but not as a usual one.
    let all = windows(a[1]), usual = all.filter { words($0, kAXSubroleAttribute) == kAXStandardWindowSubrole }
    guard let w = (usual.isEmpty ? all : usual).max(by: { let (p, q) = (rect($0) ?? .zero, rect($1) ?? .zero); return p.width * p.height < q.width * q.height }), let r = rect(w) else { fail("no window") }
    print(Int(r.minX), Int(r.minY), Int(r.width), Int(r.height))
case "front":
    NSRunningApplication(processIdentifier: pid_t(a[1])!)?.activate(options: [.activateAllWindows])
case "find", "tree":
    var left = 20000
    for w in windows(a[1]) {
        walk(w, 0, &left) { e, names in
            if a[0] == "tree" ? !names.isEmpty : names.contains(where: { $0.trimmingCharacters(in: .whitespacesAndNewlines) == a[2] }) { say(e, names) }
        }
    }
case "menu":
    guard let bar = get(app(a[1]), kAXMenuBarAttribute) else { fail("no menu bar") }
    guard let top = kids(bar as! AXUIElement).first(where: { words($0, kAXTitleAttribute) == a[2] }), let list = kids(top).first else { fail("no menu \(a[2])") }
    guard let item = kids(list).first(where: { words($0, kAXTitleAttribute) == a[3] }) else { fail("no entry \(a[3]): \(kids(list).map { words($0, kAXTitleAttribute) })") }
    if (get(item, kAXEnabledAttribute) as? Bool) == false { fail("the entry \(a[3]) is off") }
    let r = AXUIElementPerformAction(item, kAXPressAction as CFString)
    if r != .success { fail("the entry could not be chosen: \(r.rawValue)") }
case "move": mouse(.mouseMoved, point(1))
case "click": click(point(1), a.count > 3 ? a[3] : "left")
case "drag": drag(point(1), point(3))
case "wheel": wheel(point(1), Int32(number(3)))
case "key": keys(a[1])
case "type": write(a[1])
default: fail("unknown: \(a)")
}
