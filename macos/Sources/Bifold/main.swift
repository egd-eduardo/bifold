import BifoldUI

// The app starts itself as a helper when it needs an administrator.
Main.serve()
MainActor.assumeIsolated { Main.run() }
