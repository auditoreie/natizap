//! This crate's text in Brazilian Portuguese; see `natizap_ui::i18n`.

use natizap_ui::Catalog;

/// The translations of this crate's text.
pub const PT_BR: Catalog = &[
    (
        "natizap {version} is ready",
        "natizap {version} está pronto",
    ),
    ("Restart", "Reiniciar"),
    ("Installing the update…", "Instalando a atualização…"),
    ("natizap {version} is out", "natizap {version} disponível"),
    ("Download", "Baixar"),
    ("Look for updates", "Procurar atualizações"),
    (
        "Asks GitHub for new releases of this fork, which learns your address. Nothing is installed until you click.",
        "Pergunta ao GitHub por novas versões deste fork, que fica sabendo seu endereço de rede. Nada é instalado até você clicar.",
    ),
    (
        "Could not save this choice: it returns on restart.",
        "Não foi possível salvar esta escolha: ela volta ao reiniciar.",
    ),
    ("Try again", "Tentar de novo"),
];

#[cfg(test)]
mod tests {
    #[test]
    fn the_catalog_is_sound() {
        natizap_ui::i18n::check(super::PT_BR);
    }
}
