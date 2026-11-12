.class Lfx/java/naming/Kid2;
.super Lfx/java/naming/Sup2;
.source "SourceFile"


# instance fields
.field size:I


# direct methods
.method public constructor <init>()V
    .registers 1

    .line 106
    invoke-direct {p0}, Lfx/java/naming/Sup2;-><init>()V

    return-void
.end method


# virtual methods
.method public e()I
    .registers 1

    .line 110
    iget p0, p0, Lfx/java/naming/Kid2;->size:I

    return p0
.end method
