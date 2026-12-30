def main [
    volume: string # Podman volume containing the Rust toolchain
    image: string # destination image tag
]: nothing -> nothing {
    let source = (^podman volume inspect --format '{{.Mountpoint}}' $volume)
    let recipe = [
        'FROM docker.io/messense/cargo-zigbuild:0.24.1'
        'COPY . /opt/rustup/'
        'ENV RUSTUP_HOME=/opt/rustup'
    ]
    ($recipe
        | str join (char newline)
        | ^podman build --pull=never --file - --tag $image ($source | str trim))
}
