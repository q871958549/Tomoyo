cask "tomoyo" do
  version "4.3.0"
  sha256 "f335ca1afce444a43940220be9a327284565758793add50e0f62c1e7385b825b"

  url "https://github.com/q871958549/Tomoyo/releases/download/v#{version}/Tomoyo-v#{version}-macos-arm64.dmg"
  name "Tomoyo Launcher"
  desc "Ultra-low-memory native desktop command launcher and productivity suite"
  homepage "https://github.com/q871958549/Tomoyo"

  depends_on macos: ">= :ventura"
  depends_on arch: :arm64

  app "Tomoyo.app"
  binary "#{appdir}/Tomoyo.app/Contents/MacOS/tomoyo-cli"

  zap trash: [
    "~/Library/Application Support/Tomoyo",
    "~/Library/LaunchAgents/dev.tomoyo.launcher.plist",
  ]
end
