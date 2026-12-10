#!/usr/bin/env bash
# Point Casks/skills.rb in chasegiunta/homebrew-tap (shared with PopStack's
# cask) at the release in dist/.
# Needs GH_TOKEN with write access to the tap (CI: the TAP_TOKEN secret).
set -euo pipefail
cd "$(dirname "$0")/.."
ROOT="$(pwd -P)"
TAP="chasegiunta/homebrew-tap"
VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
SHA256=$(cat "$ROOT/dist/Skills-$VERSION.dmg.sha256")

WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
gh repo clone "$TAP" "$WORK" -- --depth 1 --quiet
mkdir -p "$WORK/Casks"
cat > "$WORK/Casks/skills.rb" <<CASK
cask "skills" do
  version "$VERSION"
  sha256 "$SHA256"

  url "https://github.com/chasegiunta/skills-desk/releases/download/v#{version}/Skills-#{version}.dmg"
  name "Skills"
  desc "Manage agent skills installed with npx skills"
  homepage "https://github.com/chasegiunta/skills-desk"

  livecheck do
    url "https://github.com/chasegiunta/skills-desk/releases/latest/download/appcast.xml"
    strategy :sparkle, &:short_version
  end

  auto_updates true
  depends_on macos: :monterey

  app "Skills.app"

  zap trash: [
    "~/Library/Application Support/Skills Desk",
    "~/Library/Caches/chasegiunta.skills",
    "~/Library/HTTPStorages/chasegiunta.skills",
    "~/Library/Preferences/chasegiunta.skills.plist",
  ]

  caveats <<~EOS
    Skills runs \`npx skills\`, so it needs Node.js 22.20 or later.
  EOS
end
CASK

cd "$WORK"
if git diff --quiet -- Casks/skills.rb && git ls-files --error-unmatch Casks/skills.rb >/dev/null 2>&1; then
  echo "Cask already at $VERSION"
  exit 0
fi
git add Casks/skills.rb
git -c user.name="github-actions[bot]" -c user.email="41898282+github-actions[bot]@users.noreply.github.com" \
  commit --quiet -m "skills $VERSION"
gh auth setup-git >/dev/null 2>&1 || true
git push --quiet origin HEAD
echo "Tap updated to $VERSION"
