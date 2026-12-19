# Real-time audio thread

Code that runs on the audio thread (the render/mix callback and everything it calls) must never block or wait.

- No heap allocation or deallocation. Preallocate at load time; drop old data on another thread.
- No locks (`Mutex`, `RwLock`), no blocking channels, no waiting on other threads.
- No file or network I/O, no logging, no printing.
- Talk to the game and the loader threads only through lock-free queues and atomics.
- Tests check the rendering path with an allocation guard (REQ-CORE-001).
