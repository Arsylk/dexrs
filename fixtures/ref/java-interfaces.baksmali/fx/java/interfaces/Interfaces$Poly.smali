.class public abstract Lfx/java/interfaces/Interfaces$Poly;
.super Ljava/lang/Object;
.source "Interfaces.java"

# interfaces
.implements Lfx/java/interfaces/Interfaces$Shape;


# annotations
.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lfx/java/interfaces/Interfaces;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x409
    name = "Poly"
.end annotation


# direct methods
.method public constructor <init>()V
    .registers 1

    .line 77
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method


# virtual methods
.method public describe()Ljava/lang/String;
    .registers 3

    .line 82
    invoke-virtual {p0}, Lfx/java/interfaces/Interfaces$Poly;->sides()I

    move-result v0

    new-instance v1, Ljava/lang/StringBuilder;

    invoke-direct {v1}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v1, v0}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v0

    const-string v1, " sides"

    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v0

    return-object v0
.end method

.method public abstract sides()I
.end method
