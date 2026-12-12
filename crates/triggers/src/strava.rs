use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::Error;

pub const KIND: &str = "trigger.stravaActivity";
pub const REGISTRATION: &str = "strava_activity";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Aspect {
    Create,
    Update,
    Delete,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Activity {
    pub application_id: i64,
    pub athlete_id: i64,
    pub aspects: Vec<Aspect>,
}

impl Activity {
    pub fn parse(config: &Value) -> Result<Self, Error> {
        let application_id = config_id(config, "applicationId")
            .ok_or(Error::Strava("enter the positive Strava application ID"))?;
        let athlete_id = config_id(config, "athleteId")
            .ok_or(Error::Strava("enter the positive Strava athlete ID"))?;
        let mut aspects = Vec::new();
        for value in config["aspects"]
            .as_str()
            .unwrap_or("create,update,delete")
            .split(',')
        {
            let aspect = match value.trim() {
                "create" => Aspect::Create,
                "update" => Aspect::Update,
                "delete" => Aspect::Delete,
                _ => {
                    return Err(Error::Strava(
                        "use a comma-separated list of create, update, and delete",
                    ));
                }
            };
            if !aspects.contains(&aspect) {
                aspects.push(aspect);
            }
        }
        Ok(Self {
            application_id,
            athlete_id,
            aspects,
        })
    }

    pub fn route_key(&self) -> String {
        route_key(self.application_id, self.athlete_id)
    }
}

fn config_id(config: &Value, name: &str) -> Option<i64> {
    config[name]
        .as_str()?
        .trim()
        .parse::<i64>()
        .ok()
        .filter(|id| *id > 0)
}

pub fn route_key(application_id: i64, athlete_id: i64) -> String {
    format!("{application_id}:{athlete_id}")
}

#[derive(Serialize, Deserialize)]
pub struct Delivery {
    pub object_type: String,
    pub aspect_type: Aspect,
    pub object_id: i64,
    pub owner_id: i64,
    pub subscription_id: i64,
    pub event_time: i64,
    #[serde(default)]
    pub updates: Map<String, Value>,
}

impl Delivery {
    pub fn is_activity(&self) -> bool {
        self.object_type == "activity"
            && self.object_id > 0
            && self.owner_id > 0
            && self.event_time > 0
    }

    pub fn is_deauthorization(&self) -> bool {
        self.object_type == "athlete"
            && self.aspect_type == Aspect::Update
            && self.owner_id > 0
            && self.object_id == self.owner_id
            && self.event_time > 0
            && (self.updates.get("authorized") == Some(&Value::Bool(false))
                || self.updates.get("authorized").and_then(Value::as_str) == Some("false"))
    }
}
