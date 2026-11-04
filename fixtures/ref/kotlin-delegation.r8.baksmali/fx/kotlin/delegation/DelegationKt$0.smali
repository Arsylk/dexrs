.class public final synthetic Lfx/kotlin/delegation/DelegationKt$0;
.super Ljava/lang/Object;
.source "SourceFile"

# interfaces
.implements Lkotlin/properties/ReadOnlyProperty;


# instance fields
.field public final synthetic f$0:Ljava/lang/Object;


# direct methods
.method public synthetic constructor <init>(Ljava/lang/Object;)V
    .registers 2

    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    iput-object p1, p0, Lfx/kotlin/delegation/DelegationKt$0;->f$0:Ljava/lang/Object;

    return-void
.end method


# virtual methods
.method public final getValue(Ljava/lang/Object;Lkotlin/reflect/KProperty;)Ljava/lang/Object;
    .registers 3

    iget-object p0, p0, Lfx/kotlin/delegation/DelegationKt$0;->f$0:Ljava/lang/Object;

    invoke-static {p0, p1, p2}, Lfx/kotlin/delegation/DelegationKt;->$r8$lambda$VZU4TIpecldrTIfjw6QklX0sIuc(Ljava/lang/Object;Ljava/lang/Object;Lkotlin/reflect/KProperty;)Ljava/lang/Object;

    move-result-object p0

    return-object p0
.end method
