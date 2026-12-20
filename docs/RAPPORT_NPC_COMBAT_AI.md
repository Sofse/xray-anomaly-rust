# NPC combat and ALife

## Cordon squad lifecycle

The [ALife task integration](RAPPORT_ALIFE_LUA_TASKS.md) connects registered stalkers to the Lua squad and its Smart Terrain. Losing the last member cancels the route and releases the board reservation. Online stalkers use directed level links and avoid default spatial restrictions. A moving NPC with external velocity retains control of its movement. Tactical coordination and local combat jobs require separate validation.

Le moteur enregistre les membres dans ALife et dans le groupe Lua. La disparition du dernier membre libère la place et annule le trajet. Les membres en ligne suivent le graphe local en évitant les cellules interdites. Le test ne valide pas les rôles tactiques en combat.
