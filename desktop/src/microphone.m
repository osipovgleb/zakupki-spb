#import <AVFoundation/AVFoundation.h>

// Called on Tauri's blocking pool. Never wait for the permission sheet on the UI thread.
bool kanzo_mic_permission(void) {
    @autoreleasepool {
        AVAuthorizationStatus status = [AVCaptureDevice authorizationStatusForMediaType:AVMediaTypeAudio];
        if (status != AVAuthorizationStatusNotDetermined) return status == AVAuthorizationStatusAuthorized;
        dispatch_semaphore_t done = dispatch_semaphore_create(0);
        [AVCaptureDevice requestAccessForMediaType:AVMediaTypeAudio completionHandler:^(BOOL granted) {
            (void)granted;
            dispatch_semaphore_signal(done);
        }];
        if (dispatch_semaphore_wait(done, dispatch_time(DISPATCH_TIME_NOW, 60LL * NSEC_PER_SEC))) return false;
        return [AVCaptureDevice authorizationStatusForMediaType:AVMediaTypeAudio] == AVAuthorizationStatusAuthorized;
    }
}

// AVFoundation delivers mono Float32 at the recognizer's rate. The delegate
// only queues new samples, never runs the recognizer on the audio callback.
@interface KanzoInput : NSObject <AVCaptureAudioDataOutputSampleBufferDelegate>
@property(nonatomic,strong) AVCaptureSession *capture;
@property(nonatomic,strong) NSMutableData *pending;
@property(nonatomic) BOOL invalid;
@end

@implementation KanzoInput
- (instancetype)init {
    if ((self = [super init])) _pending = [NSMutableData data];
    return self;
}

- (void)captureOutput:(AVCaptureOutput *)output didOutputSampleBuffer:(CMSampleBufferRef)buffer
       fromConnection:(AVCaptureConnection *)connection {
    [self acceptSample:buffer];
}

- (void)acceptSample:(CMSampleBufferRef)buffer {
    CMBlockBufferRef block = CMSampleBufferGetDataBuffer(buffer);
    const AudioStreamBasicDescription *format =
        CMAudioFormatDescriptionGetStreamBasicDescription(CMSampleBufferGetFormatDescription(buffer));
    @synchronized(self) {
        size_t bytes = block ? CMBlockBufferGetDataLength(block) : 0;
        if (!format || format->mFormatID != kAudioFormatLinearPCM ||
            !(format->mFormatFlags & kAudioFormatFlagIsFloat) ||
            format->mSampleRate != 16000 || format->mChannelsPerFrame != 1 ||
            format->mBytesPerFrame != sizeof(float) || bytes % sizeof(float) ||
            bytes > 16000 * 120 * sizeof(float) - _pending.length) {
            _invalid = YES;
            return;
        }
        if (!bytes || _invalid) return;
        NSUInteger offset = _pending.length;
        [_pending increaseLengthBy:bytes];
        if (CMBlockBufferCopyDataBytes(block, 0, bytes, (char *)_pending.mutableBytes + offset) != noErr)
            _invalid = YES;
    }
}

- (int)read:(float *)out capacity:(unsigned int)capacity {
    @synchronized(self) {
        if (_invalid) return -1;
        NSUInteger bytes = MIN(_pending.length, capacity * sizeof(float));
        if (!bytes) return 0;
        memcpy(out, _pending.bytes, bytes);
        [_pending replaceBytesInRange:NSMakeRange(0, bytes) withBytes:NULL length:0];
        return (int)(bytes / sizeof(float));
    }
}
@end

static NSDictionary *speechFormat(void) {
    return @{AVFormatIDKey:@(kAudioFormatLinearPCM), AVSampleRateKey:@16000,
        AVNumberOfChannelsKey:@1, AVLinearPCMBitDepthKey:@32, AVLinearPCMIsFloatKey:@YES,
        AVLinearPCMIsBigEndianKey:@NO, AVLinearPCMIsNonInterleaved:@NO};
}

void *kanzo_mic_begin(void) {
    @autoreleasepool {
        AVCaptureDevice *device = [AVCaptureDevice defaultDeviceWithMediaType:AVMediaTypeAudio];
        if (!device) return NULL;
        AVCaptureDeviceInput *input = [AVCaptureDeviceInput deviceInputWithDevice:device error:NULL];
        KanzoInput *mic = [KanzoInput new];
        AVCaptureSession *capture = [AVCaptureSession new];
        if (!input || ![capture canAddInput:input]) return NULL;
        [capture addInput:input];
        AVCaptureAudioDataOutput *output = [AVCaptureAudioDataOutput new];
        output.audioSettings = speechFormat();
        if (![capture canAddOutput:output]) return NULL;
        [capture addOutput:output];
        [output setSampleBufferDelegate:mic queue:dispatch_queue_create("ru.zakaz-spb.mic", DISPATCH_QUEUE_SERIAL)];
        mic.capture = capture;
        [capture startRunning];
        if (!capture.isRunning) return NULL;
        return (__bridge_retained void *)mic;
    }
}

int kanzo_mic_read(void *handle, float *out, unsigned int capacity) {
    @autoreleasepool {
        return [(__bridge KanzoInput *)handle read:out capacity:capacity];
    }
}

void kanzo_mic_end(void *handle) {
    @autoreleasepool {
        KanzoInput *mic = (__bridge_transfer KanzoInput *)handle;
        [mic.capture stopRunning];
        for (AVCaptureAudioDataOutput *output in mic.capture.outputs)
            [output setSampleBufferDelegate:nil queue:NULL];
        mic.capture = nil;
    }
}

// The offline test exercises the same conversion, delegate and incremental reads.
int kanzo_read_pcm(const char *path, float *out, unsigned int capacity) {
    @autoreleasepool {
        NSURL *url = [NSURL fileURLWithFileSystemRepresentation:path isDirectory:NO relativeToURL:nil];
        AVURLAsset *asset = [AVURLAsset URLAssetWithURL:url options:nil];
        __block AVAssetTrack *track = nil;
        dispatch_semaphore_t ready = dispatch_semaphore_create(0);
        [asset loadTracksWithMediaType:AVMediaTypeAudio completionHandler:^(NSArray<AVAssetTrack *> *tracks, NSError *error) {
            if (!error) track = tracks.firstObject;
            dispatch_semaphore_signal(ready);
        }];
        if (dispatch_semaphore_wait(ready, dispatch_time(DISPATCH_TIME_NOW, 5LL * NSEC_PER_SEC))) return -1;
        if (!track) return -1;
        AVAssetReader *reader = [AVAssetReader assetReaderWithAsset:asset error:NULL];
        AVAssetReaderTrackOutput *output = [AVAssetReaderTrackOutput assetReaderTrackOutputWithTrack:track outputSettings:speechFormat()];
        if (![reader canAddOutput:output]) return -1;
        [reader addOutput:output];
        if (![reader startReading]) return -1;
        KanzoInput *mic = [KanzoInput new];
        CMSampleBufferRef sample;
        while ((sample = [output copyNextSampleBuffer])) {
            [mic acceptSample:sample];
            CFRelease(sample);
        }
        if (reader.status != AVAssetReaderStatusCompleted) return -1;
        unsigned int size = 0;
        while (size < capacity) {
            int n = [mic read:out + size capacity:MIN(960, capacity - size)];
            if (n < 0) return -1;
            if (!n) break;
            size += n;
        }
        return (int)size;
    }
}
