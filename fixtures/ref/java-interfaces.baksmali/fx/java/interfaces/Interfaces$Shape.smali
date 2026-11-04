.class public interface abstract Lfx/java/interfaces/Interfaces$Shape;
.super Ljava/lang/Object;
.source "Interfaces.java"


# annotations
.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lfx/java/interfaces/Interfaces;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x609
    name = "Shape"
.end annotation


# static fields
.field public static final NAME:Ljava/lang/String; = "shape"

.field public static final SIDES:I = 0x0

.field public static final UNIT:D = 1.0


# direct methods
.method public static countSides()I
    .registers 1

    .line 47
    invoke-static {}, Lfx/java/interfaces/Interfaces$Shape;->secretStatic()I

    move-result v0

    return v0
.end method

.method public static fmt(D)Ljava/lang/String;
    .registers 3
    .param p0, "d"    # D
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "d"
        }
    .end annotation

    .line 35
    invoke-static {p0, p1}, Ljava/lang/String;->valueOf(D)Ljava/lang/String;

    move-result-object v0

    return-object v0
.end method

.method private static secretStatic()I
    .registers 1

    .line 43
    const/4 v0, 0x1

    return v0
.end method

.method private secretTag()Ljava/lang/String;
    .registers 2

    .line 39
    const-string v0, "#0"

    return-object v0
.end method

.method public static unit()Lfx/java/interfaces/Interfaces$Shape;
    .registers 1

    .line 26
    new-instance v0, Lfx/java/interfaces/Interfaces$Shape$1;

    invoke-direct {v0}, Lfx/java/interfaces/Interfaces$Shape$1;-><init>()V

    return-object v0
.end method


# virtual methods
.method public abstract area()D
.end method

.method public describe()Ljava/lang/String;
    .registers 4

    .line 14
    invoke-interface {p0}, Lfx/java/interfaces/Interfaces$Shape;->name()Ljava/lang/String;

    move-result-object v0

    invoke-interface {p0}, Lfx/java/interfaces/Interfaces$Shape;->area()D

    move-result-wide v1

    invoke-static {v1, v2}, Lfx/java/interfaces/Interfaces$Shape;->fmt(D)Ljava/lang/String;

    move-result-object v1

    new-instance v2, Ljava/lang/StringBuilder;

    invoke-direct {v2}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v2, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v0

    const-string v2, ":"

    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v0

    return-object v0
.end method

.method public name()Ljava/lang/String;
    .registers 2

    .line 18
    const-string v0, "shape"

    return-object v0
.end method

.method public tagged()Ljava/lang/String;
    .registers 4

    .line 22
    invoke-direct {p0}, Lfx/java/interfaces/Interfaces$Shape;->secretTag()Ljava/lang/String;

    move-result-object v0

    invoke-interface {p0}, Lfx/java/interfaces/Interfaces$Shape;->name()Ljava/lang/String;

    move-result-object v1

    new-instance v2, Ljava/lang/StringBuilder;

    invoke-direct {v2}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v2, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v0

    return-object v0
.end method
