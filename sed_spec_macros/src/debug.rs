//L-----------------------------------------------------------------------------
//L Copyright (C) Péter Kardos
//L Please refer to the full license distributed with this software.
//L-----------------------------------------------------------------------------

use proc_macro2::TokenStream;
use quote::{ToTokens, quote};
use syn::{Data, DeriveInput, Error, Ident, Member, spanned::Spanned as _};

pub struct Debug {
    name: Ident,
    members: Vec<Member>,
}

impl Debug {
    pub fn parse(input: DeriveInput) -> Result<Self, syn::Error> {
        let Data::Struct(data_struct) = input.data else {
            return Err(Error::new(input.span(), "expected a struct"));
        };

        let members: Vec<_> = data_struct
            .fields
            .into_iter()
            .enumerate()
            .map(|(index, field)| match field.ident {
                Some(ident) => Member::from(ident),
                None => Member::from(index),
            })
            .collect();

        Ok(Self { name: input.ident, members })
    }
}

impl ToTokens for Debug {
    fn to_tokens(&self, tokens: &mut TokenStream) {
        let Self { name, members } = self;
        let indices = members.iter().enumerate().map(|(index, _)| index as u16);
        let member_names = members.iter().map(|member| match member {
            Member::Named(ident) => ident.to_string(),
            Member::Unnamed(index) => index.index.to_string(),
        });

        tokens.extend(quote! {
            #[automatically_derived]
            impl ::core::fmt::Debug for #name {
                fn fmt(&self, f: &mut ::core::fmt::Formatter<'_>) -> ::core::fmt::Result {
                    let mut output = f.debug_struct(::core::stringify!(#name));
                    #(
                        if let ::core::option::Option::Some(value) = &self.#members {
                            if ::sed_spec::secrets::is_sensitive_data(
                                <Self as ::sed_packet::Object>::TABLE,
                                #indices,
                            )
                            {
                                output.field(#member_names, &"<REDACTED>");
                            } else {
                                output.field(#member_names, value);
                            }
                        }
                    )*
                    output.finish()
                }
            }
        });
    }
}
