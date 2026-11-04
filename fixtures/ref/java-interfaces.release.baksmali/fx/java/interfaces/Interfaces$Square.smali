.class public Lfx/java/interfaces/Interfaces$Square;
.super Ljava/lang/Object;
.source "Interfaces.java"

# interfaces
.implements Lfx/java/interfaces/Interfaces$Shape;
.implements Lfx/java/interfaces/Interfaces$Named;


# annotations
.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lfx/java/interfaces/Interfaces;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x9
    name = "Square"
.end annotation


# instance fields
.field final side:D


# direct methods
.method public constructor <init>(D)V
    .registers 3
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "side"
        }
    .end annotation

    .line 61
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 62
    iput-wide p1, p0, Lfx/java/interfaces/Interfaces$Square;->side:D

    return-void
.end method


# virtual methods
.method public area()D
    .registers 3

    .line 67
    iget-wide v0, p0, Lfx/java/interfaces/Interfaces$Square;->side:D

    mul-double/2addr v0, v0

    return-wide v0
.end method

.method public name()Ljava/lang/String;
    .registers 3

    .line 72
    invoke-super {p0}, Lfx/java/interfaces/Interfaces$Shape;->name()Ljava/lang/String;

    move-result-object v0

    invoke-super {p0}, Lfx/java/interfaces/Interfaces$Named;->name()Ljava/lang/String;

    move-result-object p0

    new-instance v1, Ljava/lang/StringBuilder;

    invoke-direct {v1}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v1, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    const-string v0, "/"

    invoke-virtual {v1, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v1, p0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v1}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object p0

    return-object p0
.end method
