.class public Lfx/java/generics/Generics$Leaf;
.super Lfx/java/generics/Generics$Node;
.source "Generics.java"


# annotations
.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lfx/java/generics/Generics;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x9
    name = "Leaf"
.end annotation

.annotation system Ldalvik/annotation/Signature;
    value = {
        "Lfx/java/generics/Generics$Node<",
        "Lfx/java/generics/Generics$Leaf;",
        ">;"
    }
.end annotation


# instance fields
.field public weight:I


# direct methods
.method public constructor <init>()V
    .registers 1

    .line 60
    invoke-direct {p0}, Lfx/java/generics/Generics$Node;-><init>()V

    return-void
.end method
