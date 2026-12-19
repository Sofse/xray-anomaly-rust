//! CSE_Temporary belongs to the server ID pool, outside the ALife graph.
//! Its only STATE field is the node ID. There is no UPDATE body or SCOP record.
use super::*;

#[derive(Clone, Debug)]
pub struct RocketDefinition {
    pub section: String,
    pub visual: String,
    pub factory: &'static str,
}

impl RocketDefinition {
    pub fn from_settings(cfg:&xray_core::ltx_loader::OwnedLtxDocument,section:&str) -> Option<Self> {
        let factory=match cfg.read_str(section,"class")? {
            "G_FAKE"=>"wpn_grenade_fake",
            "G_RPG7"=>"wpn_grenade_rpg7",
            _=>return None,
        };
        Some(Self {section:section.into(),visual:cfg.read_str(section,"visual")?.to_owned(),factory})
    }
}

#[derive(Clone, Debug)]
pub struct ServerRocket {
    pub id: u16,
    pub definition: RocketDefinition,
    pub initiator: u16,
    pub node_id: u32,
    pub position:[f32;3],
    pub velocity:[f32;3],
}

impl AlifeManager {
    pub fn rockets(&self) -> &BTreeMap<u16,ServerRocket>{ &self.rockets }

    pub(crate) fn spawn_rocket(&mut self,def:&RocketDefinition,initiator:Option<u16>, position:[f32;3],velocity:[f32;3]) -> Result<u16,String> {
        let initiator=initiator.or(self.host_actor_id).ok_or("missing rocket initiator")?;
        let node_id=self.entity(initiator).ok_or("missing rocket owner")?.level_vertex_id;
        let id=self.new_game_server_ids.as_mut().ok_or("no server ID pool")?.allocate().map_err(|e|format!("rocket: {e:?}"))?;
        self.rockets.insert(id,ServerRocket{id,definition:def.clone(),initiator,node_id,position,velocity});
        Ok(id)
    }

    pub(crate) fn move_rocket(&mut self,id:u16,position:[f32;3],velocity:[f32;3])->Result<(),String>{
        let rocket=self.rockets.get_mut(&id).ok_or_else(||format!("rocket {id} missing from server"))?;
        rocket.position=position;
        rocket.velocity=velocity;
        Ok(())
    }

    pub(crate) fn retire_rockets_except(&mut self, active:&BTreeSet<u16>)->Result<(),String>{
        let expired=self.rockets.keys().copied().filter(|id|!active.contains(id)).collect::<Vec<_>>();
        for id in expired {
            self.new_game_server_ids.as_mut().ok_or("no rocket ID pool")?.release(id,self.tick).map_err(|e|format!("rocket removal: {e:?}"))?;
            self.rockets.remove(&id);
        }
        Ok(())
    }
}
