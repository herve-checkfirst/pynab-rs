from nabz_voix import securite


def test_code_format_et_normalisation():
    code = securite.nouveau_code()
    assert code.startswith("NABZ-") and len(code) == 19
    assert securite.normaliser_code(code.lower().replace("-", " ")) == code
    assert securite.normaliser_code(code[5:]) == code  # préfixe oublié
    assert securite.normaliser_code("NABZ-ABC") == ""


def test_jeton_unique_et_empreinte():
    a, b = securite.nouveau_jeton(), securite.nouveau_jeton()
    assert a != b and a.startswith("nbz_") and len(a) > 40
    assert securite.empreinte(a) != a and len(securite.empreinte(a)) == 64


def test_limiteur_fenetre_glissante():
    temps = [0.0]
    limiteur = securite.LimiteurEssais(2, 60, horloge=lambda: temps[0])
    limiteur.echec("ip")
    limiteur.echec("ip")
    assert limiteur.bloque("ip") and not limiteur.bloque("autre")
    temps[0] = 61
    assert not limiteur.bloque("ip")


def test_limiteur_oublie_les_cles_sans_echec_recent():
    temps = [0.0]
    limiteur = securite.LimiteurEssais(2, 10, horloge=lambda: temps[0])
    limiteur.echec("1.2.3.4")
    assert not limiteur.bloque("5.6.7.8") and "5.6.7.8" not in limiteur.echecs
    temps[0] = 20
    assert not limiteur.bloque("1.2.3.4") and limiteur.echecs == {}
