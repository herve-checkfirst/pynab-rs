"""Protocole d'appariement de deux lapins par messages directs Mastodon
(ProposalProtocol.md) : messages envoyés depuis la page de réglages."""

PROTOCOL_MESSAGES = {
    "proposal": "Would you accept to be my spouse? "
    "(NabPairing Proposal - https://github.com/nabaztag2018/pynab)",
    "acceptation": "Oh yes, I do accept to be your spouse "
    "(NabPairing Acceptation - https://github.com/nabaztag2018/pynab)",
    "rejection": "Sorry, I cannot be your spouse right now "
    "(NabPairing Rejection - https://github.com/nabaztag2018/pynab)",
    "divorce": "I think we should split. Can we skip the lawyers? "
    "(NabPairing Divorce - https://github.com/nabaztag2018/pynab)",
    "ears": "Let's dance (NabPairing Ears {left} {right} - "
    "https://github.com/nabaztag2018/pynab)",
}


def send_dm(mastodon_client, target, message, params=None):
    """Envoie un message du protocole à target, en message direct."""
    message_str = PROTOCOL_MESSAGES[message].format(**(params or {}))
    status = "@" + target + " " + message_str
    return mastodon_client.status_post(status, visibility="direct")
