.class public Lfx/java/generics/Generics$Box;
.super Ljava/lang/Object;
.source "Generics.java"


# annotations
.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lfx/java/generics/Generics;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x9
    name = "Box"
.end annotation

.annotation system Ldalvik/annotation/MemberClasses;
    value = {
        Lfx/java/generics/Generics$Box$Ref;
    }
.end annotation

.annotation system Ldalvik/annotation/Signature;
    value = {
        "<T:",
        "Ljava/lang/Object;",
        ">",
        "Ljava/lang/Object;"
    }
.end annotation


# instance fields
.field private value:Ljava/lang/Object;
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "TT;"
        }
    .end annotation
.end field


# direct methods
.method static bridge synthetic -$$Nest$fgetvalue(Lfx/java/generics/Generics$Box;)Ljava/lang/Object;
    .registers 1

    iget-object p0, p0, Lfx/java/generics/Generics$Box;->value:Ljava/lang/Object;

    return-object p0
.end method

.method public constructor <init>(Ljava/lang/Object;)V
    .registers 2
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "value"
        }
    .end annotation

    .annotation system Ldalvik/annotation/Signature;
        value = {
            "(TT;)V"
        }
    .end annotation

    .line 16
    .local p0, "this":Lfx/java/generics/Generics$Box;, "Lfx/java/generics/Generics$Box<TT;>;"
    .local p1, "value":Ljava/lang/Object;, "TT;"
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 17
    iput-object p1, p0, Lfx/java/generics/Generics$Box;->value:Ljava/lang/Object;

    .line 18
    return-void
.end method


# virtual methods
.method public get()Ljava/lang/Object;
    .registers 2
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "()TT;"
        }
    .end annotation

    .line 21
    .local p0, "this":Lfx/java/generics/Generics$Box;, "Lfx/java/generics/Generics$Box<TT;>;"
    iget-object v0, p0, Lfx/java/generics/Generics$Box;->value:Ljava/lang/Object;

    return-object v0
.end method

.method public map(Ljava/util/function/Function;)Lfx/java/generics/Generics$Box;
    .registers 4
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "f"
        }
    .end annotation

    .annotation system Ldalvik/annotation/Signature;
        value = {
            "<R:",
            "Ljava/lang/Object;",
            ">(",
            "Ljava/util/function/Function<",
            "-TT;+TR;>;)",
            "Lfx/java/generics/Generics$Box<",
            "TR;>;"
        }
    .end annotation

    .line 29
    .local p0, "this":Lfx/java/generics/Generics$Box;, "Lfx/java/generics/Generics$Box<TT;>;"
    .local p1, "f":Ljava/util/function/Function;, "Ljava/util/function/Function<-TT;+TR;>;"
    new-instance v0, Lfx/java/generics/Generics$Box;

    iget-object v1, p0, Lfx/java/generics/Generics$Box;->value:Ljava/lang/Object;

    invoke-interface {p1, v1}, Ljava/util/function/Function;->apply(Ljava/lang/Object;)Ljava/lang/Object;

    move-result-object v1

    invoke-direct {v0, v1}, Lfx/java/generics/Generics$Box;-><init>(Ljava/lang/Object;)V

    return-object v0
.end method

.method public set(Ljava/lang/Object;)V
    .registers 2
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "value"
        }
    .end annotation

    .annotation system Ldalvik/annotation/Signature;
        value = {
            "(TT;)V"
        }
    .end annotation

    .line 25
    .local p0, "this":Lfx/java/generics/Generics$Box;, "Lfx/java/generics/Generics$Box<TT;>;"
    .local p1, "value":Ljava/lang/Object;, "TT;"
    iput-object p1, p0, Lfx/java/generics/Generics$Box;->value:Ljava/lang/Object;

    .line 26
    return-void
.end method
