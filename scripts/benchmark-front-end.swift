// Measure the startup slice before Svelte mounts, using macOS JavaScriptCore.
// Run only on trusted, local Vite builds. See docs/ARTWORK_STORAGE.md.
import Foundation
import JavaScriptCore

func stop(_ reason: String) -> Never {
    FileHandle.standardError.write(Data((reason + "\n").utf8))
    exit(1)
}

func preview(_ folder: String) throws -> String {
    let path = URL(fileURLWithPath: folder).appendingPathComponent("assets")
    let files = try FileManager.default.contentsOfDirectory(at: path, includingPropertiesForKeys: nil)
    func asset(_ ext: String) throws -> String {
        let matches = files.filter { $0.pathExtension == ext }
        guard matches.count == 1 else { stop("The benchmark expects one JS and one CSS bundle.") }
        let file = matches[0]
        let code = try String(contentsOf: file, encoding: .utf8)
        print("\(file.lastPathComponent) \(code.utf8.count) bytes")
        return code
    }
    let js = try asset("js")
    _ = try asset("css")
    return js
}

// The Vite entry point resolves #app directly before calling Svelte's mount().
// Keep this boundary explicit. If the bundle changes, fail instead of timing a partial run.
let prelude = """
class Node { get firstChild(){return null} get nextSibling(){return null} }
class Element extends Node {}
class Text extends Node {}
globalThis.window = globalThis;
globalThis.navigator = {userAgent:""};
globalThis.document = {
    createElement() { return {relList: {supports: () => true}} },
    getElementById(id) { if (id === 'app') throw '__LENS_MOUNT__' }
};
"""
func measure(_ js: String) -> Double {
    autoreleasepool {
        guard let context = JSContext() else { stop("Could not start JavaScriptCore.") }
        context.evaluateScript(prelude)
        let start = DispatchTime.now().uptimeNanoseconds
        context.evaluateScript(js)
        let elapsed = DispatchTime.now().uptimeNanoseconds - start
        guard context.exception?.toString() == "__LENS_MOUNT__" else {
            stop("Did not reach the mount point. \(context.exception?.toString() ?? "") \(context.exception?.forProperty("stack")?.toString() ?? "")")
        }
        return Double(elapsed) / 1e6
    }
}

let args = CommandLine.arguments
guard (3...4).contains(args.count), let pairs = Int(args.count == 4 ? args[3] : "30"), (1...500).contains(pairs)
else { stop("Pass two local Vite build directories and an optional sample count from 1 to 500.") }
let pages = try [preview(args[1]), preview(args[2])]
var samples = [[Double](), [Double]()]
for pair in -2..<pairs {
    for index in pair.isMultiple(of: 2) ? [0, 1] : [1, 0] {
        let elapsed = measure(pages[index])
        if pair >= 0 { samples[index].append(elapsed) }
    }
}
for (name, values) in zip(["baseline", "candidate"], samples) {
    let sorted = values.sorted()
    func quantile(_ p: Double) -> Double { sorted[Int(ceil(p * Double(sorted.count))) - 1] }
    print("\(name) raw ms \(values)")
    print("\(name) n=\(values.count) p50=\(quantile(0.5)) ms p90=\(quantile(0.9)) ms")
}
