# Mudanças no avif-decode 3.0.0

- `Cargo.toml`: o `rav1d` é usado sem o código em assembly, que exige o `nasm` para compilar. Fica mais lento, mas
  só é usado quando falta a extensão de AV1 no Windows.
- Sem o programa de linha de comando e os testes. O código de `src` é o original.
