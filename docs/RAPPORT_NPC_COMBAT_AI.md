# NPC combat and ALife

## Cordon squad lifecycle

The [ALife task integration](RAPPORT_ALIFE_LUA_TASKS.md) connects registered stalkers to the Lua squad and its Smart Terrain. Losing the last member cancels the route and releases the board reservation. Online stalkers and mutants use directed level links and avoid default spatial restrictions. A moving NPC with external velocity retains control of its movement. The stock monster registration callback gives the squad control of task selection. Combat decisions, attacks and client animations require separate validation.

Le moteur enregistre les membres dans ALife et dans le groupe Lua. La disparition du dernier membre libère la place et annule le trajet. Les membres en ligne suivent le graphe local en évitant les cellules interdites. Le script serveur des mutants confie au groupe le choix des tâches. Le combat et les animations côté client restent à vérifier.
