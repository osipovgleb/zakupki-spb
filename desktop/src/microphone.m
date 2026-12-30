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

// Access is serialized by the Rust session lock. No path or audio is exposed to the webview.
static AVAudioRecorder *recorder;

bool kanzo_mic_begin(unsigned int seconds) {
    @autoreleasepool {
        NSURL *url = [NSURL fileURLWithPath:[NSTemporaryDirectory() stringByAppendingPathComponent:
            [NSString stringWithFormat:@"kanzo-%@.caf", NSUUID.UUID.UUIDString]]];
        NSDictionary *format = @{ AVFormatIDKey: @(kAudioFormatLinearPCM),
            AVSampleRateKey: @16000, AVNumberOfChannelsKey: @1, AVLinearPCMBitDepthKey: @16 };
        recorder = [[AVAudioRecorder alloc] initWithURL:url settings:format error:NULL];
        if ([recorder recordForDuration:seconds]) return true;
        recorder = nil;
        [[NSFileManager defaultManager] removeItemAtURL:url error:NULL];
        return false;
    }
}

// AVAudioFile converts to non-interleaved Float32. Also used by the offline test.
int kanzo_read_pcm(const char *path, float *out, unsigned int capacity) {
    @autoreleasepool {
        NSURL *url = [NSURL fileURLWithFileSystemRepresentation:path isDirectory:NO relativeToURL:nil];
        AVAudioFile *file = [[AVAudioFile alloc] initForReading:url error:NULL];
        if (!file || file.processingFormat.channelCount != 1 || file.processingFormat.sampleRate != 16000) return -1;
        if (file.length <= 0) return 0;
        AVAudioFrameCount count = (AVAudioFrameCount)MIN(file.length, capacity);
        AVAudioPCMBuffer *buffer = [[AVAudioPCMBuffer alloc] initWithPCMFormat:file.processingFormat frameCapacity:count];
        if (!buffer || ![file readIntoBuffer:buffer frameCount:count error:NULL] || !buffer.floatChannelData) return -1;
        memcpy(out, buffer.floatChannelData[0], buffer.frameLength * sizeof(float));
        return (int)buffer.frameLength;
    }
}

int kanzo_mic_end(float *out, unsigned int capacity) {
    @autoreleasepool {
        AVAudioRecorder *current = recorder;
        recorder = nil;
        if (!current) return -1;
        [current stop];
        NSURL *url = current.url;
        int count = out ? kanzo_read_pcm(url.fileSystemRepresentation, out, capacity) : 0;
        [[NSFileManager defaultManager] removeItemAtURL:url error:NULL];
        return count;
    }
}
