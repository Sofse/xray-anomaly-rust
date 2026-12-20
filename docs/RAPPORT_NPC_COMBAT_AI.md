# NPC combat and ALife

## Cordon squad lifecycle

The [ALife task integration](RAPPORT_ALIFE_LUA_TASKS.md) connects registered stalkers to the Lua squad and its Smart Terrain. Losing the last member cancels the route and releases the board reservation. This test exercises server simulation. Tactical coordination and local combat jobs require separate validation.

Le moteur enregistre les membres dans ALife et dans le groupe Lua. La disparition du dernier membre libère la place et annule le trajet. Le test ne valide pas les rôles tactiques en combat.
