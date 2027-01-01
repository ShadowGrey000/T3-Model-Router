//! Words the local rules know besides the English ones in routes.json: Spanish,
//! French, German, Portuguese, Italian and Arabic. The user's own keywords come
//! first. Entries that are also common English words are left out or spelled long.

/// Openings that name a task kind, in the order Spanish, French, German,
/// Portuguese, Italian, Arabic.
pub(super) fn triggers(kind: &str) -> &'static [&'static str] {
    match kind {
        "Explain" => &[
            "explica", "explique", "explicar", "explícame", "explicame", "describe", "describir", "dime", "qué", "que es", "que hace", "por qué", "por que", "cómo", "como", "cuándo", "cuando", "cuál", "cual", "dónde", "donde", "quién",
            "expliquez", "expliquer", "explique-moi", "décris", "décrivez", "décrire", "dis-moi", "pourquoi", "comment fonctionne", "comment marche", "comment faire", "comment puis-je", "comment peut-on", "qu'est-ce", "que fait", "quel", "quelle", "est-ce que",
            "erkläre", "erklär", "erkläre mir", "erklären", "beschreibe", "beschreiben", "sag mir", "warum", "wieso", "wie", "was ist", "was macht", "was bedeutet", "was sind", "wann", "welche", "welcher", "welches", "wo",
            "explicar", "descreva", "descreve", "diga", "o que", "qual", "quais", "quando", "onde",
            "spiega", "spiegami", "spiegare", "descrivi", "descrivere", "dimmi", "perché", "perche", "come funziona", "come posso", "come si", "cosa", "quale", "quali", "dove",
            "اشرح", "إشرح", "وضح", "صف", "أخبرني", "اخبرني", "ما", "ماذا", "لماذا", "كيف", "متى", "أين", "اين", "هل", "شرح",
        ],
        "Write" => &[
            "documenta", "documente", "documentar", "resuma", "resumir", "traduce", "traduzca", "traducir", "redacta", "redactar",
            "documentez", "documenter", "résume", "résumez", "résumer", "traduis", "traduisez", "traduire", "rédige", "rédigez", "rédiger",
            "dokumentiere", "dokumentieren", "fasse zusammen", "übersetze", "übersetzen", "formuliere", "verfasse",
            "traduza", "traduzir", "redija", "redigir",
            "documentare", "riassumi", "riassumere", "traduci", "tradurre",
            "وثق", "وثّق", "لخص", "لخّص", "ترجم", "صغ",
        ],
        "Verify" => &[
            "prueba", "pruebe", "probar", "comprueba", "compruebe", "comprobar", "verifica", "verifique", "verificar", "valida", "valide", "validar", "ejecuta las pruebas", "ejecutar las pruebas", "añade pruebas", "escribe pruebas",
            "teste", "testez", "tester", "vérifie", "vérifiez", "vérifier", "validez", "valider", "lance les tests", "lancez les tests", "ajoute des tests", "écris des tests",
            "testen", "prüfe", "prüfen", "überprüfe", "überprüfen", "verifiziere", "validiere", "führe die tests aus", "starte die tests", "schreibe tests", "füge tests hinzu",
            "testar", "confira", "execute os testes", "rode os testes", "adicione testes", "escreva testes",
            "testa", "testare", "controlla", "controllare", "verificare", "esegui i test", "aggiungi test", "scrivi test",
            "اختبر", "إختبر", "تحقق", "تأكد من", "افحص", "شغل الاختبارات", "شغّل الاختبارات", "أضف اختبارات", "اضف اختبارات", "اكتب اختبارات",
        ],
        "Review" => &[
            "revisa", "revise", "revisar", "audita", "auditar", "evalúa", "evalua", "evaluar",
            "relis", "relisez", "révise", "révisez", "réviser", "auditez", "auditer", "évalue", "évaluez", "évaluer", "passe en revue",
            "überarbeite nicht", "begutachte", "bewerte", "bewerten", "auditiere",
            "reveja", "audite", "avalie", "avaliar",
            "revisiona", "revisionare", "valuta", "valutare", "esamina criticamente",
            "راجع", "دقق", "دقّق", "قيم", "قيّم", "مراجعة",
        ],
        "Design" => &[
            "diseña", "diseñe", "diseñar", "planifica", "planifique", "planificar", "planea", "compara", "compare", "comparar", "propón", "propon", "proponga", "proponer", "recomienda", "recomiende", "recomendar",
            "conçois", "concevez", "concevoir", "planifie", "planifiez", "planifier", "comparez", "comparer", "proposez", "proposer", "recommande", "recommandez",
            "entwirf", "entwerfe", "entwerfen", "plane", "planen", "vergleiche", "vergleichen", "schlage vor", "schlage", "empfehle", "empfiehl",
            "projete", "projetar", "planeje", "planejar", "proponha", "recomende",
            "progetta", "progettare", "pianifica", "pianificare", "confronta", "confrontare", "proponi", "proporre", "consiglia",
            "صمم", "صمّم", "خطط", "قارن", "اقترح", "إقترح", "أوصي", "تصميم",
        ],
        "Diagnose" => &[
            "diagnostica", "diagnostique", "diagnosticar", "depura", "depure", "depurar", "investiga", "investigue", "investigar", "analiza", "analice", "analizar", "averigua",
            "diagnostiquez", "diagnostiquer", "débogue", "déboguez", "déboguer", "enquête", "analysez", "analyser", "trouve pourquoi",
            "diagnostiziere", "debugge", "untersuche", "untersuchen", "analysiere", "analysieren", "finde heraus",
            "analise", "analisar", "descubra por que",
            "diagnosticare", "indaga", "analizzare", "analizza", "scopri perché",
            "شخص", "شخّص", "حلل", "حلّل", "تتبع", "تحرى",
        ],
        "Inspect" => &[
            "inspecciona", "inspeccione", "inspeccionar", "lee", "leer", "lista", "enumera", "busca", "busque", "buscar", "encuentra", "encuentre", "encontrar", "explora", "explorar", "examina", "examine", "examinar", "identifica",
            "inspecte", "inspectez", "inspecter", "lisez", "liste", "listez", "lister", "cherche", "cherchez", "chercher", "trouve", "trouvez", "trouver", "explorez", "explorer", "examinez", "examiner", "identifie", "identifiez",
            "inspiziere", "lies", "lese", "lesen", "liste auf", "suche", "suchen", "finde", "finden", "erkunde", "untersuche den code", "identifiziere", "schau dir",
            "inspecione", "leia", "ler", "liste", "busque", "procure", "encontre", "explore", "identifique",
            "ispeziona", "ispezionare", "leggi", "leggere", "elenca", "cerca", "cercare", "trova", "trovare", "esplora", "esplorare", "esamina", "esaminare",
            "اقرأ", "إقرأ", "اقرا", "اعرض", "ابحث", "إبحث", "استكشف", "إستكشف", "حدد", "جد", "اجمع",
        ],
        "Change" => &[
            "crea", "cree", "crear", "construye", "construya", "construir", "implementa", "implemente", "implementar", "desarrolla", "desarrollar", "cambia", "cambie", "cambiar", "escribe", "escriba", "escribir", "añade", "anade", "añada", "añadir", "agrega", "agregue", "agregar", "edita", "editar", "modifica", "modifique", "modificar", "arregla", "arregle", "arreglar", "corrige", "corrija", "corregir", "repara", "reparar", "soluciona", "solucionar", "resuelve", "resolver", "elimina", "elimine", "eliminar", "borra", "borrar", "quita", "quitar", "reemplaza", "reemplazar", "mejora", "mejore", "mejorar", "actualiza", "actualice", "actualizar", "mueve", "mover", "migra", "migrar", "optimiza", "optimizar", "refactoriza", "refactorizar", "renombra", "renombrar", "configura", "configurar", "integra", "integrar", "haz", "hacer",
            "crée", "créez", "créer", "construis", "construisez", "construire", "implémente", "implémentez", "implémenter", "développe", "développez", "développer", "changez", "changer", "écris", "écrivez", "écrire", "ajoute", "ajoutez", "ajouter", "modifie", "modifiez", "modifier", "corrigez", "corriger", "répare", "réparez", "réparer", "résous", "résolvez", "résoudre", "supprime", "supprimez", "supprimer", "enlève", "enlever", "remplace", "remplacez", "remplacer", "améliore", "améliorez", "améliorer", "mets à jour", "mettez à jour", "mettre à jour", "déplace", "déplacer", "migre", "migrer", "optimisez", "optimiser", "refactorise", "refactoriser", "renomme", "renommez", "renommer", "configurez", "configurer", "intègre", "intégrer", "fais", "faites",
            "erstelle", "erstellen", "baue", "bauen", "implementiere", "implementieren", "entwickle", "entwickeln", "ändere", "ändern", "schreibe", "schreib", "schreiben", "füge", "ergänze", "bearbeite", "bearbeiten", "korrigiere", "korrigieren", "behebe", "beheben", "repariere", "reparieren", "löse", "entferne", "entfernen", "lösche", "löschen", "ersetze", "ersetzen", "verbessere", "verbessern", "aktualisiere", "aktualisieren", "verschiebe", "verschieben", "migriere", "optimiere", "optimieren", "refaktoriere", "benenne", "konfiguriere", "konfigurieren", "integriere", "richte", "mach", "mache",
            "crie", "criar", "construa", "desenvolva", "desenvolver", "mude", "mudar", "altere", "alterar", "escreva", "escrever", "adicione", "adicionar", "acrescente", "edite", "conserte", "consertar", "corrigir", "repare", "resolva", "remova", "remover", "exclua", "excluir", "apague", "apagar", "substitua", "substituir", "melhore", "melhorar", "atualize", "atualizar", "mova", "migre", "otimize", "otimizar", "refatore", "refatorar", "renomeie", "renomear", "integre", "faça", "fazer",
            "creare", "costruisci", "costruire", "implementare", "sviluppa", "sviluppare", "cambiare", "scrivi", "scrivere", "aggiungi", "aggiungere", "modificare", "correggi", "correggere", "ripara", "riparare", "sistemare", "risolvi", "risolvere", "rimuovi", "rimuovere", "cancella", "cancellare", "sostituisci", "sostituire", "migliora", "migliorare", "aggiorna", "aggiornare", "sposta", "spostare", "ottimizza", "ottimizzare", "rifattorizza", "rinomina", "rinominare", "configurare",
            "أنشئ", "انشئ", "أنشيء", "إنشاء", "ابن", "إبن", "نفذ", "نفّذ", "طور", "طوّر", "غير", "غيّر", "اكتب", "أكتب", "أضف", "اضف", "إضافة", "اضافة", "عدل", "عدّل", "تعديل", "أصلح", "اصلح", "إصلاح", "اصلاح", "صلح", "صلّح", "حل", "احذف", "إحذف", "حذف", "أزل", "ازل", "استبدل", "إستبدل", "حسن", "حسّن", "تحسين", "حدث", "حدّث", "تحديث", "انقل", "أنقل", "رتب", "أعد", "اعد", "اجعل", "إجعل", "اربط", "ادمج",
        ],
        _ => &[],
    }
}

/// German puts the verb last after "kannst du" and "bitte".
pub(super) const GERMAN_ENDS: [(&str, &str); 4] = [
    ("Change", "(?:erstellen|bauen|implementieren|entwickeln|ändern|schreiben|hinzufügen|ergänzen|bearbeiten|korrigieren|beheben|reparieren|lösen|entfernen|löschen|ersetzen|verbessern|aktualisieren|verschieben|optimieren|umbenennen|konfigurieren|einrichten)"),
    ("Verify", "(?:testen|prüfen|überprüfen|verifizieren|validieren)"),
    ("Explain", "(?:erklären|beschreiben)"),
    ("Diagnose", "(?:untersuchen|analysieren)"),
];

/// Words that open a limit on the work instead of a task.
pub(super) const GUARD: &str = r"(?i)^(?:(?:no|nunca|jamás|sin|evita|evite|mantén|manten|conserva|asegúrate|asegurate|si|excepto|salvo|solo usa)|(?:ne|jamais|sans|évite|évitez|garde|gardez|conserve|conservez|assure-toi|assurez-vous|sauf)|(?:nicht|niemals|kein|keine|keinen|ohne|vermeide|behalte|stelle sicher|stell sicher|wenn|falls|außer|(?:ver)?ändere (?:nichts|keine)|bearbeite (?:nichts|keine))|(?:não|nao|sem|mantenha|certifique-se|se|exceto)|(?:non|mai|senza|mantieni|assicurati|tranne)|(?:لا|بدون|دون|تجنب|حافظ|تأكد أن|تأكد ان|إذا|اذا|باستثناء|إلا|فقط استخدم))(?:$|[^\p{L}\d_])|^n'";

/// The same kinds of words inside a phrase.
pub(super) const GUARDED: &str = r"(?i)\b(?:sin|evitando|sans|ohne|sem|senza|بدون|دون)\b";

pub(super) const READ_ONLY: &str = r"(?im)\b(?:(?:solo|sólo) lectura|sin (?:modificar|cambiar|editar|tocar)(?: nada| (?:el )?código| (?:los |ningún )?archivos?)|no (?:modifiques|modifique|cambies|cambie|edites|edite|toques|toque) (?:nada|(?:el )?código|(?:los |ningún )?archivos?)|lecture seule|sans (?:rien )?(?:modifier|changer|toucher)(?: le code| les fichiers| aucun fichier)?|ne (?:modifie|modifiez|change|changez|touche|touchez) (?:rien|pas (?:le code|les fichiers)|aucun fichier)|nur (?:lesen|analysieren)|(?:ändere|verändere|bearbeite) (?:nichts|keine dateien)|ohne (?:etwas|den code|dateien) zu (?:ändern|verändern|bearbeiten)|(?:ohne|keine) änderungen|(?:somente|apenas|só) leitura|não (?:modifique|altere|mude|edite) (?:nada|o código|(?:os |nenhum )?arquivos?)|sem (?:modificar|alterar|mudar|editar) (?:nada|o código|(?:os |nenhum )?arquivos?)|sola lettura|non (?:modificare|cambiare|toccare) (?:nulla|niente|il codice|i file|alcun file)|senza (?:modificare|cambiare|toccare) (?:nulla|niente|il codice|i file)|(?:للقراءة|قراءة) فقط|(?:لا|بدون|دون) (?:تعدل|تعدّل|تغير|تغيّر|تعديل|تغيير)(?: أي شيء| اي شيء| شيئا| شيئًا| الكود| الملفات| أي ملف| اي ملف| أي ملفات)?)(?:\s*(?:[,،.;؛!]|$))";

pub(super) const NO_TESTS: &str = r"(?i)\b(?:sin (?:hacer |ejecutar )?(?:pruebas|tests?)|no (?:ejecutes|ejecute|corras|hagas) (?:las |los |ninguna )?(?:pruebas?|tests?)|sans tests?|ne (?:lance|lancez|exécute|exécutez) (?:pas|aucun)(?: de| les)? tests?|(?:ohne|keine) tests?|sem testes?|não (?:execute|rode|faça) (?:os |nenhum )?testes?|senza test|non eseguire (?:i )?test|(?:بدون|دون|لا تشغل|لا تشغّل|لا تجر) (?:أي |اي )?(?:الاختبارات|اختبارات|اختبار))\b";

/// Words that start running something, which a request without tests forbids.
pub(super) const RUNS: &str = r"(?i)^(?:ejecuta|ejecutar|prueba|probar|lance|lancez|teste|testez|tester|führe|starte|testen|execute|rode|testar|esegui|testa|testare|شغل|شغّل|اختبر)\b";

/// A change that starts from something broken.
pub(super) const FIX: &str = r"(?i)^(?:arregla|arregle|arreglar|corrige|corrija|corregir|repara|reparar|soluciona|solucionar|resuelve|resolver|corrigez|corriger|répare|réparez|réparer|résous|résoudre|korrigiere|korrigieren|behebe|beheben|repariere|reparieren|löse|conserte|consertar|corrigir|resolva|correggi|correggere|ripara|riparare|sistemare|risolvi|risolvere|أصلح|اصلح|إصلاح|اصلاح|صلح|صلّح|حل)\b";

/// Words between two tasks. Arabic writes "and" onto the next word.
pub(super) const JOIN: &str = r"(?:y\s+(?:luego|después|despues)|y|luego|et\s+(?:puis|ensuite)|et|puis|und\s+(?:dann|danach)|und|dann|e\s+(?:depois|então|poi)|e|depois|poi|ثم)";

/// Polite and ordering words before a task.
pub(super) const LEAD: &str = r"(?i)^(?:(?:por favor|primero|primeramente|luego|después|despues|finalmente|también|tambien|además|puedes|puede|podrías|podría|quiero que|necesito que|quiero|necesito|ayúdame a|s'il te plaît|s'il vous plaît|stp|svp|d'abord|ensuite|puis|enfin|aussi|également|peux-tu|pouvez-vous|pourrais-tu|pourriez-vous|je veux que tu|je voudrais que tu|je voudrais|je veux|aide-moi à|bitte|zuerst|danach|dann|anschließend|schließlich|außerdem|auch|kannst du|können sie|könntest du|ich möchte|ich will|hilf mir|primeiro|depois|também|por fim|você pode|pode|poderia|quero que você|preciso que você|me ajude a|per favore|per piacere|prima|poi|infine|anche|inoltre|puoi|potresti|vorrei che|voglio che|vorrei|voglio|aiutami a|من فضلك|لو سمحت|رجاء|رجاءً|أولا|أولاً|أولًا|اولا|ثم|بعد ذلك|أخيرا|أخيراً|أيضا|أيضاً|ايضا|هل يمكنك|هل تستطيع|ممكن|يمكنك|أريد منك أن|أريد أن|اريد ان|أريدك أن|ساعدني في)[,،\s]+)+";

pub(super) const RISKS: &[&str] = &[
    "seguridad", "producción", "credenciales", "autenticación", "autorización", "pagos", "facturación", "migración", "cifrado", "pérdida de datos", "concurrencia", "privacidad",
    "sécurité", "identifiants", "authentification", "autorisation", "paiements", "facturation", "chiffrement", "perte de données", "confidentialité",
    "sicherheit", "produktion", "zugangsdaten", "authentifizierung", "autorisierung", "zahlungen", "abrechnung", "verschlüsselung", "datenverlust", "datenschutz", "nebenläufigkeit",
    "segurança", "produção", "credenciais", "autenticação", "autorização", "pagamentos", "faturamento", "migração", "criptografia", "perda de dados", "concorrência",
    "sicurezza", "produzione", "credenziali", "autenticazione", "autorizzazione", "pagamenti", "fatturazione", "migrazione", "crittografia", "perdita di dati",
    "الأمان", "الامان", "أمان", "الإنتاج", "الانتاج", "كلمات المرور", "كلمة المرور", "المصادقة", "تسجيل الدخول", "الصلاحيات", "المدفوعات", "الدفع", "الفوترة", "التشفير", "فقدان البيانات", "الخصوصية",
];

pub(super) const SMALL: &[&str] = &[
    "errata", "erratas", "error tipográfico", "ortografía", "faute de frappe", "fautes de frappe", "coquille", "orthographe", "tippfehler", "rechtschreibung", "erro de digitação", "ortografia", "refuso", "refusi",
    "خطأ إملائي", "خطأ مطبعي", "أخطاء إملائية",
];
