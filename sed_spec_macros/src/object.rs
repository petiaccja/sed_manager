//L-----------------------------------------------------------------------------
//L Copyright (C) Péter Kardos
//L Please refer to the full license distributed with this software.
//L-----------------------------------------------------------------------------

use proc_macro2::{Span, TokenStream};
use quote::{ToTokens, format_ident, quote};
use syn::punctuated::Punctuated;
use syn::spanned::Spanned;
use syn::token::Comma;
use syn::{Attribute, Data, DeriveInput, Error, Expr, Generics, Ident, Member, Meta};

use crate::type_ext::TypeExt;

/// Derives the `Object` trait.
pub struct Object {
    name: Ident,
    generics: Generics,
    table: Expr,
    update_method: UpdateMethod,
    active_fields_method: ActiveFieldsMethod,
    field_index_consts: Vec<FieldIndexConst>,
}

impl Object {
    pub fn parse(input: DeriveInput) -> Result<Self, syn::Error> {
        let table = parse_table_expr(&input.attrs, input.span())?;

        let Data::Struct(data_struct) = input.data else {
            return Err(Error::new(input.span(), "expected a struct"));
        };

        for field in &data_struct.fields {
            if !field.ty.is_option() {
                return Err(Error::new(field.ty.span(), "every field of an `Object` must be an `Option<T>`"));
            }
        }

        let fields: Vec<_> = data_struct
            .fields
            .into_iter()
            .enumerate()
            .map(|(index, field)| match field.ident {
                Some(ident) => Member::from(ident),
                None => Member::from(index),
            })
            .collect();

        Ok(Self {
            name: input.ident,
            generics: input.generics,
            table,
            update_method: UpdateMethod { fields: fields.clone() },
            active_fields_method: ActiveFieldsMethod { fields: fields.clone() },
            field_index_consts: fields
                .into_iter()
                .enumerate()
                .map(|(index, member)| FieldIndexConst { index: index as u16, member })
                .collect(),
        })
    }
}

impl ToTokens for Object {
    fn to_tokens(&self, tokens: &mut TokenStream) {
        let Self { name, generics, table, update_method, active_fields_method, field_index_consts } = self;
        let (impl_generics, ty_generics, where_clause) = generics.split_for_impl();
        let field_count = field_index_consts.len() as u16;

        tokens.extend(quote! {
            #[automatically_derived]
            impl #impl_generics ::sed_packet::Object for #name #ty_generics #where_clause {
                const TABLE: ::sed_packet::TableRef = #table;
                type Ref = ::sed_packet::ObjectRef<{Self::TABLE.to_u64()}>;
                const FIELD_COUNT : u16 = #field_count;
                #active_fields_method
                #update_method
            }

            impl #name {
                #(#field_index_consts)*
            }
        });
    }
}

struct UpdateMethod {
    fields: Vec<Member>,
}

impl ToTokens for UpdateMethod {
    fn to_tokens(&self, tokens: &mut TokenStream) {
        let fields = self.fields.iter().map(|field| {
            quote! {
                if other.#field.is_some() {
                    self.#field = other.#field;
                }
            }
        });
        tokens.extend(quote! {
            fn update(&mut self, other: Self) {
                #(#fields)*
            }
        })
    }
}

struct ActiveFieldsMethod {
    fields: Vec<Member>,
}

impl ToTokens for ActiveFieldsMethod {
    fn to_tokens(&self, tokens: &mut TokenStream) {
        let fields = self.fields.iter().enumerate().map(|(index, field)| {
            let index = index as u16;
            quote! {
                if self.#field.is_some() {
                    result.push(#index);
                }
            }
        });

        tokens.extend(quote! {
            fn active_fields(&self) -> ::std::vec::Vec<u16> {
                let mut result = Vec::new();
                #(#fields)*
                result
            }
        })
    }
}

struct FieldIndexConst {
    index: u16,
    member: Member,
}

impl ToTokens for FieldIndexConst {
    fn to_tokens(&self, tokens: &mut TokenStream) {
        let Self { index, member } = self;
        match member {
            Member::Named(ident) => {
                let const_ident = format_ident!("{}", ident.to_string().to_uppercase());
                tokens.extend(quote! { pub const #const_ident: u16 = #index; })
            }
            Member::Unnamed(_) => (),
        }
    }
}

fn parse_table_expr(attrs: &[Attribute], span: Span) -> Result<Expr, Error> {
    let Some(object_attr) = attrs.iter().find(|attr| attr.path().is_ident("object")) else {
        return Err(Error::new(span, "missing attribute `object(table = <TABLEREF>)`"));
    };

    let list = object_attr.meta.require_list()?;
    let list_items = list.parse_args_with(|parse_buffer: &syn::parse::ParseBuffer<'_>| {
        Punctuated::<Meta, Comma>::parse_terminated(parse_buffer)
    })?;

    let Some(table_meta) = list_items.first() else {
        return Err(Error::new(span, "missing meta `table = <TABLEREF>`"));
    };

    let nvp = table_meta.require_name_value()?;
    if !nvp.path.is_ident("table") {
        return Err(Error::new(
            nvp.path.span(),
            format!("unexpected key `{}`, only the `table` key is accepted", nvp.path.to_token_stream()),
        ));
    }
    Ok(nvp.value.clone())
}

#[cfg(test)]
mod tests {
    use syn::parse_quote;

    use super::*;

    fn example() -> Object {
        let input = parse_quote! {
            #[object(table = TEST)]
            struct Test {
                foo: Option<TestRef>,
                bar: Option<String>,
            }
        };
        Object::parse(input).unwrap()
    }

    #[test]
    fn impl_object_trait_active_fields() {
        let result = example().active_fields_method.to_token_stream();
        let expected = quote! {
            fn active_fields(&self) -> ::std::vec::Vec<u16> {
                let mut result = Vec::new();
                if self.foo.is_some() {
                    result.push(0u16);
                }
                if self.bar.is_some() {
                    result.push(1u16);
                }
                result
            }
        };
        assert_eq!(result.to_string(), expected.to_string());
    }

    #[test]
    fn impl_object_trait_update() {
        let result = example().update_method.to_token_stream();
        let expected = quote! {
            fn update(&mut self, other: Self) {
                if other.foo.is_some() {
                    self.foo = other.foo;
                }
                if other.bar.is_some() {
                    self.bar = other.bar;
                }
            }
        };
        assert_eq!(result.to_string(), expected.to_string());
    }
}
