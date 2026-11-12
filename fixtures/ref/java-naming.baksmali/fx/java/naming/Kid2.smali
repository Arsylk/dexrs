.class Lfx/java/naming/Kid2;
.super Lfx/java/naming/Sup2;
.source "Members.java"


# instance fields
.field size:I


# direct methods
.method constructor <init>()V
    .registers 1

    .line 106
    invoke-direct {p0}, Lfx/java/naming/Sup2;-><init>()V

    return-void
.end method


# virtual methods
.method e()I
    .registers 2

    .line 110
    iget v0, p0, Lfx/java/naming/Kid2;->size:I

    return v0
.end method
