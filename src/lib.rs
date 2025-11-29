use proc_macro::TokenStream;
use quote::quote;
use syn::{
    parse_macro_input, FnArg, ImplItem, ItemImpl, Pat, PatType, PathArguments, Type, Error,
};

#[allow(dead_code)]
#[proc_macro_attribute]
pub fn injectable(_attr: TokenStream, item: TokenStream) -> TokenStream {
    // Parse the impl block
    let input = parse_macro_input!(item as ItemImpl);

    // Find fn new(...)
    let new_fn = input.items.iter().find_map(|it| {
        if let ImplItem::Fn(f) = it {
            if f.sig.ident == "new" {
                Some(f)
            } else {
                None
            }
        } else {
            None
        }
    });

    let new_fn = match new_fn {
        Some(f) => f,
        None => {
            return Error::new_spanned(
                input.self_ty,
                "expected an `impl` block containing `fn new(...) -> Self`",
            )
            .to_compile_error()
            .into();
        }
    };

    // Struct to hold parameter info
    struct Param {
        ident: syn::Ident,
        ty: Type,           // Full type as declared: Arc<MyRepository>
        inner_ty: Type,     // Type to resolve: MyRepository
        is_arc: bool,
    }

    let mut params = Vec::new();

    // Extract parameters
    for arg in new_fn.sig.inputs.iter() {
        if let FnArg::Typed(PatType { pat, ty, .. }) = arg {
            if let Pat::Ident(pat_ident) = &**pat {
                let ident = pat_ident.ident.clone();
                let full_ty = (**ty).clone();
                let mut is_arc = false;
                let mut inner_ty = full_ty.clone();

                // Detect Arc<T> and extract T
                if let Type::Path(type_path) = &**ty {
                    if let Some(seg) = type_path.path.segments.last() {
                        if seg.ident == "Arc" {
                            is_arc = true;

                            // Extract the inner type T from Arc<T>
                            if let PathArguments::AngleBracketed(args) = &seg.arguments {
                                if let Some(syn::GenericArgument::Type(inner)) = args.args.first() {
                                    inner_ty = inner.clone();
                                }
                            }
                        }
                    }
                }

                params.push(Param {
                    ident,
                    ty: full_ty,
                    inner_ty,
                    is_arc,
                });
            } else {
                return Error::new_spanned(
                    pat,
                    "unsupported parameter pattern; expected identifier patterns like `x: Type`",
                )
                .to_compile_error()
                .into();
            }
        }
    }

    // Field declarations (use full type)
    let field_decls = params.iter().map(|p| {
        let ident = &p.ident;
        let ty = &p.ty;
        quote! { #ident: #ty }
    });

    // Resolve calls (resolve inner type, which returns Arc<T>)
    let resolve_calls = params.iter().map(|p| {
        let inner_ty = &p.inner_ty;
        quote! { c.resolve::<#inner_ty>() }
    });

    // Struct name
    let struct_ident = match &*input.self_ty {
        syn::Type::Path(tp) => &tp.path.segments.last().unwrap().ident,
        _ => {
            return Error::new_spanned(
                input.self_ty,
                "unsupported self type in impl; expected a simple type path",
            )
            .to_compile_error()
            .into();
        }
    };

    // Generate tokens
    let expanded = quote! {
        // Generated struct
        struct #struct_ident {
            #(#field_decls),*
        }

        // Original impl block
        #input

        // Implement Injectable trait
        impl ::luminos_contracts::container::Injectable for #struct_ident {
            fn __register<C: ::luminos_contracts::container::Contract>(container: &C) {
                container.bind::<#struct_ident, _>(|c| {
                    ::std::sync::Arc::new(Self::new(#(#resolve_calls),*))
                });
            }
        }
    };

    TokenStream::from(expanded)
}
