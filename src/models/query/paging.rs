macro_rules! paged_query {
    ($name:ident { $($extra:ident: $ty:ty),* $(,)? }) => {
        #[derive(Debug, serde::Serialize, serde::Deserialize, Default, Clone)]
        pub struct $name {
            pub q: Option<String>,
            $(pub $extra: $ty,)*
            pub limit: Option<i32>,
            pub offset: Option<i32>,
            pub linked_partitioning: Option<bool>,
        }
    };
}

pub(crate) use paged_query;

#[derive(Debug, serde::Serialize, serde::Deserialize, Default, Clone)]
pub struct Paging {
    pub limit: Option<i32>,
    pub offset: Option<i32>,
    pub linked_partitioning: Option<bool>,
}
