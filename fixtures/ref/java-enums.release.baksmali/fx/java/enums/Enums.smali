.class public Lfx/java/enums/Enums;
.super Ljava/lang/Object;
.source "Enums.java"


# annotations
.annotation system Ldalvik/annotation/MemberClasses;
    value = {
        Lfx/java/enums/Enums$Simple;,
        Lfx/java/enums/Enums$Planet;,
        Lfx/java/enums/Enums$Empty;,
        Lfx/java/enums/Enums$Op;,
        Lfx/java/enums/Enums$Mode;,
        Lfx/java/enums/Enums$Single;
    }
.end annotation


# static fields
.field public static final START:Lfx/java/enums/Enums$Mode;


# instance fields
.field public current:Lfx/java/enums/Enums$Simple;


# direct methods
.method static constructor <clinit>()V
    .registers 1

    .line 170
    sget-object v0, Lfx/java/enums/Enums$Mode;->ON:Lfx/java/enums/Enums$Mode;

    sput-object v0, Lfx/java/enums/Enums;->START:Lfx/java/enums/Enums$Mode;

    return-void
.end method

.method public constructor <init>()V
    .registers 2

    .line 7
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 169
    sget-object v0, Lfx/java/enums/Enums$Simple;->A:Lfx/java/enums/Enums$Simple;

    iput-object v0, p0, Lfx/java/enums/Enums;->current:Lfx/java/enums/Enums$Simple;

    return-void
.end method

.method public static applyAll(II)I
    .registers 8
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "a",
            "b"
        }
    .end annotation

    .line 154
    invoke-static {}, Lfx/java/enums/Enums$Op;->values()[Lfx/java/enums/Enums$Op;

    move-result-object v0

    array-length v1, v0

    const/4 v2, 0x0

    move v3, v2

    :goto_0
    if-ge v2, v1, :cond_0

    aget-object v4, v0, v2

    .line 155
    invoke-virtual {v4, p0, p1}, Lfx/java/enums/Enums$Op;->apply(II)I

    move-result v5

    invoke-virtual {v4}, Lfx/java/enums/Enums$Op;->symbol()Ljava/lang/String;

    move-result-object v4

    invoke-virtual {v4}, Ljava/lang/String;->length()I

    move-result v4

    add-int/2addr v5, v4

    add-int/2addr v3, v5

    add-int/lit8 v2, v2, 0x1

    goto :goto_0

    :cond_0
    return v3
.end method

.method public static collections()I
    .registers 4

    .line 162
    sget-object v0, Lfx/java/enums/Enums$Simple;->A:Lfx/java/enums/Enums$Simple;

    sget-object v1, Lfx/java/enums/Enums$Simple;->C:Lfx/java/enums/Enums$Simple;

    invoke-static {v0, v1}, Ljava/util/EnumSet;->of(Ljava/lang/Enum;Ljava/lang/Enum;)Ljava/util/EnumSet;

    move-result-object v0

    .line 163
    new-instance v1, Ljava/util/EnumMap;

    const-class v2, Lfx/java/enums/Enums$Simple;

    invoke-direct {v1, v2}, Ljava/util/EnumMap;-><init>(Ljava/lang/Class;)V

    .line 164
    sget-object v2, Lfx/java/enums/Enums$Simple;->B:Lfx/java/enums/Enums$Simple;

    const/4 v3, 0x2

    invoke-static {v3}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object v3

    invoke-virtual {v1, v2, v3}, Ljava/util/EnumMap;->put(Ljava/lang/Enum;Ljava/lang/Object;)Ljava/lang/Object;

    .line 165
    invoke-virtual {v0}, Ljava/util/EnumSet;->size()I

    move-result v0

    invoke-virtual {v1}, Ljava/util/EnumMap;->size()I

    move-result v1

    add-int/2addr v0, v1

    return v0
.end method

.method public static count()I
    .registers 2

    .line 139
    invoke-static {}, Lfx/java/enums/Enums$Simple;->values()[Lfx/java/enums/Enums$Simple;

    move-result-object v0

    array-length v0, v0

    invoke-static {}, Lfx/java/enums/Enums$Empty;->values()[Lfx/java/enums/Enums$Empty;

    move-result-object v1

    array-length v1, v1

    add-int/2addr v0, v1

    return v0
.end method

.method public static describe(Lfx/java/enums/Enums$Planet;Lfx/java/enums/Enums$Planet;)Ljava/lang/String;
    .registers 8
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "p",
            "q"
        }
    .end annotation

    .line 144
    invoke-virtual {p0}, Lfx/java/enums/Enums$Planet;->name()Ljava/lang/String;

    move-result-object v0

    invoke-virtual {p0}, Lfx/java/enums/Enums$Planet;->ordinal()I

    move-result v1

    invoke-virtual {p0, p1}, Lfx/java/enums/Enums$Planet;->compareTo(Ljava/lang/Enum;)I

    move-result v2

    invoke-virtual {p0, p1}, Lfx/java/enums/Enums$Planet;->equals(Ljava/lang/Object;)Z

    move-result v3

    if-ne p0, p1, :cond_0

    const/4 p1, 0x1

    goto :goto_0

    :cond_0
    const/4 p1, 0x0

    :goto_0
    invoke-virtual {p0}, Lfx/java/enums/Enums$Planet;->surfaceGravity()D

    move-result-wide v4

    new-instance p0, Ljava/lang/StringBuilder;

    invoke-direct {p0}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {p0, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {p0, v1}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    invoke-virtual {p0, v2}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    invoke-virtual {p0, v3}, Ljava/lang/StringBuilder;->append(Z)Ljava/lang/StringBuilder;

    invoke-virtual {p0, p1}, Ljava/lang/StringBuilder;->append(Z)Ljava/lang/StringBuilder;

    invoke-virtual {p0, v4, v5}, Ljava/lang/StringBuilder;->append(D)Ljava/lang/StringBuilder;

    invoke-virtual {p0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object p0

    return-object p0
.end method

.method public static parse(Ljava/lang/String;)Lfx/java/enums/Enums$Simple;
    .registers 1
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "s"
        }
    .end annotation

    .line 135
    invoke-static {p0}, Lfx/java/enums/Enums$Simple;->valueOf(Ljava/lang/String;)Lfx/java/enums/Enums$Simple;

    move-result-object p0

    return-object p0
.end method

.method public static pick(Z)Lfx/java/enums/Enums$Op;
    .registers 1
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "t"
        }
    .end annotation

    if-eqz p0, :cond_0

    .line 149
    sget-object p0, Lfx/java/enums/Enums$Op;->PLUS:Lfx/java/enums/Enums$Op;

    return-object p0

    :cond_0
    sget-object p0, Lfx/java/enums/Enums$Op;->TIMES:Lfx/java/enums/Enums$Op;

    return-object p0
.end method

.method public static switchOver(Lfx/java/enums/Enums$Simple;)I
    .registers 2
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "s"
        }
    .end annotation

    .line 110
    invoke-virtual {p0}, Lfx/java/enums/Enums$Simple;->ordinal()I

    move-result p0

    const/4 v0, 0x1

    if-eqz p0, :cond_1

    if-eq p0, v0, :cond_0

    const/4 p0, 0x0

    return p0

    :cond_0
    const/4 p0, 0x2

    return p0

    :cond_1
    return v0
.end method

.method public static switchOverPlanet(Lfx/java/enums/Enums$Planet;)I
    .registers 3
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "p"
        }
    .end annotation

    .line 122
    invoke-virtual {p0}, Lfx/java/enums/Enums$Planet;->ordinal()I

    move-result p0

    const/4 v0, 0x1

    if-eqz p0, :cond_2

    const/4 v1, 0x2

    if-eq p0, v0, :cond_1

    if-eq p0, v1, :cond_0

    const/4 p0, 0x0

    return p0

    :cond_0
    const/4 p0, 0x3

    return p0

    :cond_1
    return v1

    :cond_2
    return v0
.end method


# virtual methods
.method public toggle()Lfx/java/enums/Enums$Mode;
    .registers 3

    .line 173
    iget-object v0, p0, Lfx/java/enums/Enums;->current:Lfx/java/enums/Enums$Simple;

    sget-object v1, Lfx/java/enums/Enums$Simple;->A:Lfx/java/enums/Enums$Simple;

    if-ne v0, v1, :cond_0

    sget-object v0, Lfx/java/enums/Enums$Simple;->B:Lfx/java/enums/Enums$Simple;

    goto :goto_0

    :cond_0
    sget-object v0, Lfx/java/enums/Enums$Simple;->A:Lfx/java/enums/Enums$Simple;

    :goto_0
    iput-object v0, p0, Lfx/java/enums/Enums;->current:Lfx/java/enums/Enums$Simple;

    .line 174
    sget-object p0, Lfx/java/enums/Enums;->START:Lfx/java/enums/Enums$Mode;

    invoke-virtual {p0}, Lfx/java/enums/Enums$Mode;->run()V

    .line 175
    invoke-virtual {p0}, Lfx/java/enums/Enums$Mode;->flip()Lfx/java/enums/Enums$Mode;

    move-result-object p0

    return-object p0
.end method
