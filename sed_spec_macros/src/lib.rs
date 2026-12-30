//L-----------------------------------------------------------------------------
//L Copyright (C) Péter Kardos
//L Please refer to the full license distributed with this software.
//L-----------------------------------------------------------------------------

mod debug;
mod field_list;
mod object;
mod r#struct;
mod tokenize_field;
mod type_ext;

use proc_macro::TokenStream;
use quote::quote;
use syn::DeriveInput;

#[proc_macro_derive(Object, attributes(object))]
pub fn object(tokens: TokenStream) -> TokenStream {
    let input: DeriveInput = match syn::parse(tokens) {
        Ok(item) => item,
        Err(err) => return err.into_compile_error().into(),
    };
    // The `Debug` implementation is included in the `Object` derive. This tightly
    // couples the two, which is undesired. However, this way, it is way harder
    // to miss the custom implementation that properly filters sensitive fields.
    match (object::Object::parse(input.clone()), debug::Debug::parse(input)) {
        (Ok(object), Ok(debug)) => quote! { #object #debug }.into(),
        (Err(err), Ok(_)) => err.into_compile_error().into(),
        (_, Err(err)) => err.into_compile_error().into(),
    }
}

#[proc_macro_derive(TokenizeField, attributes(object))]
pub fn tokenize_field(tokens: TokenStream) -> TokenStream {
    let item = match syn::parse(tokens) {
        Ok(item) => item,
        Err(err) => return err.into_compile_error().into(),
    };
    match tokenize_field::tokenize_field(item) {
        Ok(tokens) => tokens.into(),
        Err(err) => err.into_compile_error().into(),
    }
}

#[proc_macro_derive(FieldList)]
pub fn field_list(tokens: TokenStream) -> TokenStream {
    let item = match syn::parse(tokens) {
        Ok(item) => item,
        Err(err) => return err.into_compile_error().into(),
    };
    match field_list::field_list(item) {
        Ok(tokens) => tokens.into(),
        Err(err) => err.into_compile_error().into(),
    }
}

#[proc_macro_derive(TokenizeStruct)]
pub fn tokenize_struct(tokens: TokenStream) -> TokenStream {
    let input = match syn::parse(tokens) {
        Ok(item) => item,
        Err(err) => return err.into_compile_error().into(),
    };
    match r#struct::tokenize_struct(input) {
        Ok(tokens) => tokens.into(),
        Err(err) => err.into_compile_error().into(),
    }
}

#[proc_macro_derive(DetokenizeStruct)]
pub fn detokenize_struct(tokens: TokenStream) -> TokenStream {
    let input = match syn::parse(tokens) {
        Ok(item) => item,
        Err(err) => return err.into_compile_error().into(),
    };
    match r#struct::detokenize_struct(input) {
        Ok(tokens) => tokens.into(),
        Err(err) => err.into_compile_error().into(),
    }
}
