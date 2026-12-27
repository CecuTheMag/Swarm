// Makes a video of a recording (recorder.ts): the frames, the pointer over them and what is
// written below. swift compose.swift <folder> <video.mp4> <still.jpg>
import AVFoundation
import AppKit

struct Frame: Decodable { let t: Double; let file: String }
struct Point: Decodable { let t: Double; let x: Double; let y: Double }
struct Caption: Decodable { let t: Double; let text: String }
struct Fast: Decodable { let from: Double; let to: Double; let into: Double }
struct Recording: Decodable {
	let length: Double, still: Double
	let frames: [Frame], pointer: [Point], clicks: [Double], captions: [Caption], fast: [Fast]
}

let scale = 1.5
let width = 1440, pageHeight = 900, strip = 124
let height = pageHeight + strip
let fps = 30.0

let folder = URL(fileURLWithPath: CommandLine.arguments[1])
let output = URL(fileURLWithPath: CommandLine.arguments[2])
let stillFile = URL(fileURLWithPath: CommandLine.arguments[3])
let rec = try JSONDecoder().decode(
	Recording.self, from: Data(contentsOf: folder.appendingPathComponent("recording.json")))

/// The recording's time that is shown at `shown` ms, and how many times faster it goes there.
func source(_ shown: Double) -> (t: Double, speed: Double) {
	var t = shown
	for f in rec.fast {
		if t <= f.from { break }
		let real = f.to - f.from
		if t < f.from + f.into { return (f.from + (t - f.from) * real / f.into, real / f.into) }
		t += real - f.into
	}
	return (t, 1)
}
let total = rec.length - rec.fast.reduce(0) { $0 + $1.to - $1.from - $1.into }

func last<T>(_ list: [T], _ t: Double, _ at: (T) -> Double) -> Int {
	var low = 0, high = list.count
	while low < high {
		let mid = (low + high) / 2
		if at(list[mid]) <= t { low = mid + 1 } else { high = mid }
	}
	return max(0, low - 1)
}

let ink = NSColor(srgbRed: 0.98, green: 0.95, blue: 0.89, alpha: 1)
let honey = NSColor(srgbRed: 1, green: 0.70, blue: 0.18, alpha: 1)
let ground = NSColor(srgbRed: 0.09, green: 0.075, blue: 0.05, alpha: 1)

func write(_ text: String, in box: NSRect, size: CGFloat, color: NSColor, centered: Bool) {
	let style = NSMutableParagraphStyle()
	style.alignment = centered ? .center : .right
	style.lineHeightMultiple = 1.05
	let words = NSAttributedString(
		string: text,
		attributes: [
			.font: NSFont.systemFont(ofSize: size, weight: .semibold), .foregroundColor: color,
			.paragraphStyle: style,
		])
	let needs = words.boundingRect(with: box.size, options: [.usesLineFragmentOrigin])
	words.draw(
		with: NSRect(
			x: box.minX, y: box.minY + (box.height - needs.height) / 2, width: box.width,
			height: needs.height), options: [.usesLineFragmentOrigin])
}

var shownFile = "", shownImage: CGImage?
func picture(_ file: String) -> CGImage {
	if file == shownFile { return shownImage! }
	let source = CGImageSourceCreateWithURL(folder.appendingPathComponent(file) as CFURL, nil)!
	shownImage = CGImageSourceCreateImageAtIndex(source, 0, nil)!
	shownFile = file
	return shownImage!
}

/// Draws the moment `shown`. The context's origin is at the bottom left.
func draw(_ shown: Double, _ context: CGContext, pointer: Bool = true) {
	let (t, speed) = source(shown)
	NSGraphicsContext.current = NSGraphicsContext(cgContext: context, flipped: false)
	context.setFillColor(ground.cgColor)
	context.fill(CGRect(x: 0, y: 0, width: width, height: height))
	context.draw(
		picture(rec.frames[last(rec.frames, t) { $0.t }].file),
		in: CGRect(x: 0, y: strip, width: width, height: pageHeight))

	context.setFillColor(honey.cgColor)
	context.fill(
		CGRect(x: 0, y: Double(strip) - 5, width: Double(width) * min(1, shown / total), height: 5))
	if let first = rec.captions.first, first.t <= t {
		write(
			rec.captions[last(rec.captions, t) { $0.t }].text,
			in: NSRect(x: 120, y: 0, width: width - 240, height: strip - 6), size: 36, color: ink,
			centered: true)
	}
	if speed > 1.5 {
		write(
			"×\(Int(speed.rounded()))", in: NSRect(x: width - 120, y: 0, width: 92, height: strip - 6),
			size: 32, color: honey, centered: false)
	}

	guard pointer, !rec.pointer.isEmpty else { return }
	let i = last(rec.pointer, t) { $0.t }
	let p = rec.pointer[i]
	let x = p.x * scale, y = Double(height) - p.y * scale
	if let click = rec.clicks.last(where: { $0 <= t }), t - click < 500 {
		let part = (t - click) / 500
		let r = 14 + 40 * part
		context.setStrokeColor(honey.withAlphaComponent(1 - part).cgColor)
		context.setLineWidth(6)
		context.strokeEllipse(in: CGRect(x: x - r, y: y - r, width: 2 * r, height: 2 * r))
	}
	let arrow = CGMutablePath()
	let shape: [(Double, Double)] = [
		(0, 0), (0, 17), (3.9, 13.4), (6.6, 19.6), (9.4, 18.4), (6.8, 12.3), (12, 12.3),
	]
	for (n, q) in shape.enumerated() {
		let corner = CGPoint(x: x + q.0 * 2.3, y: y - q.1 * 2.3)
		if n == 0 { arrow.move(to: corner) } else { arrow.addLine(to: corner) }
	}
	arrow.closeSubpath()
	context.saveGState()
	context.setShadow(
		offset: CGSize(width: 0, height: -3), blur: 7, color: NSColor.black.withAlphaComponent(0.4).cgColor)
	context.addPath(arrow)
	context.setFillColor(NSColor.black.cgColor)
	context.fillPath()
	context.restoreGState()
	context.addPath(arrow)
	context.setStrokeColor(NSColor.white.cgColor)
	context.setLineWidth(3)
	context.setLineJoin(.round)
	context.strokePath()
}

try? FileManager.default.removeItem(at: output)
let writer = try AVAssetWriter(outputURL: output, fileType: .mp4)
writer.shouldOptimizeForNetworkUse = true
let input = AVAssetWriterInput(
	mediaType: .video,
	outputSettings: [
		AVVideoCodecKey: AVVideoCodecType.h264, AVVideoWidthKey: width, AVVideoHeightKey: height,
		AVVideoColorPropertiesKey: [
			AVVideoColorPrimariesKey: AVVideoColorPrimaries_ITU_R_709_2,
			AVVideoTransferFunctionKey: AVVideoTransferFunction_ITU_R_709_2,
			AVVideoYCbCrMatrixKey: AVVideoYCbCrMatrix_ITU_R_709_2,
		],
		AVVideoCompressionPropertiesKey: [
			AVVideoAverageBitRateKey: 450_000, AVVideoProfileLevelKey: AVVideoProfileLevelH264HighAutoLevel,
			AVVideoMaxKeyFrameIntervalDurationKey: 5, AVVideoExpectedSourceFrameRateKey: 30,
		],
	])
let adaptor = AVAssetWriterInputPixelBufferAdaptor(
	assetWriterInput: input,
	sourcePixelBufferAttributes: [
		kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_32BGRA,
		kCVPixelBufferWidthKey as String: width, kCVPixelBufferHeightKey as String: height,
	])
writer.add(input)
guard writer.startWriting() else { fatalError("\(writer.error!)") }
writer.startSession(atSourceTime: .zero)

let space = CGColorSpace(name: CGColorSpace.sRGB)!
let info = CGImageAlphaInfo.premultipliedFirst.rawValue | CGBitmapInfo.byteOrder32Little.rawValue
let count = Int(total / 1000 * fps)
for n in 0..<count {
	try autoreleasepool {
		while !input.isReadyForMoreMediaData { usleep(2000) }
		var made: CVPixelBuffer?
		CVPixelBufferPoolCreatePixelBuffer(nil, adaptor.pixelBufferPool!, &made)
		let buffer = made!
		CVPixelBufferLockBaseAddress(buffer, [])
		let context = CGContext(
			data: CVPixelBufferGetBaseAddress(buffer), width: width, height: height, bitsPerComponent: 8,
			bytesPerRow: CVPixelBufferGetBytesPerRow(buffer), space: space, bitmapInfo: info)!
		draw(Double(n) / fps * 1000, context)
		CVPixelBufferUnlockBaseAddress(buffer, [])
		if !adaptor.append(buffer, withPresentationTime: CMTime(value: CMTimeValue(n), timescale: 30)) {
			throw writer.error!
		}
	}
}
input.markAsFinished()
let done = DispatchSemaphore(value: 0)
writer.finishWriting { done.signal() }
done.wait()
guard writer.status == .completed else { fatalError("\(writer.error!)") }

// The still picture: the page alone, at the video's shape.
var still = rec.still
for f in rec.fast where rec.still >= f.to { still -= f.to - f.from - f.into }
let context = CGContext(
	data: nil, width: width, height: height, bitsPerComponent: 8, bytesPerRow: 0, space: space,
	bitmapInfo: info)!
draw(still, context, pointer: false)
let file = CGImageDestinationCreateWithURL(stillFile as CFURL, "public.jpeg" as CFString, 1, nil)!
CGImageDestinationAddImage(
	file, context.makeImage()!, [kCGImageDestinationLossyCompressionQuality: 0.72] as CFDictionary)
CGImageDestinationFinalize(file)
print("\(output.lastPathComponent): \(String(format: "%.1f", total / 1000)) s, \(rec.frames.count) frames")
