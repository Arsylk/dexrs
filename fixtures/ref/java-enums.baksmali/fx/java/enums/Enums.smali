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

    .line 170
    return-void
.end method

.method public static applyAll(II)I
    .registers 9
    .param p0, "a"    # I
    .param p1, "b"    # I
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

    .line 153
    const/4 v0, 0x0

    .line 154
    .local v0, "r":I
    invoke-static {}, Lfx/java/enums/Enums$Op;->values()[Lfx/java/enums/Enums$Op;

    move-result-object v1

    array-length v2, v1

    const/4 v3, 0x0

    :goto_0
    if-ge v3, v2, :cond_0

    aget-object v4, v1, v3

    .line 155
    .local v4, "op":Lfx/java/enums/Enums$Op;
    invoke-virtual {v4, p0, p1}, Lfx/java/enums/Enums$Op;->apply(II)I

    move-result v5

    invoke-virtual {v4}, Lfx/java/enums/Enums$Op;->symbol()Ljava/lang/String;

    move-result-object v6

    invoke-virtual {v6}, Ljava/lang/String;->length()I

    move-result v6

    add-int/2addr v5, v6

    add-int/2addr v0, v5

    .line 154
    .end local v4    # "op":Lfx/java/enums/Enums$Op;
    add-int/lit8 v3, v3, 0x1

    goto :goto_0

    .line 157
    :cond_0
    return v0
.end method

.method public static collections()I
    .registers 4

    .line 162
    sget-object v0, Lfx/java/enums/Enums$Simple;->A:Lfx/java/enums/Enums$Simple;

    sget-object v1, Lfx/java/enums/Enums$Simple;->C:Lfx/java/enums/Enums$Simple;

    invoke-static {v0, v1}, Ljava/util/EnumSet;->of(Ljava/lang/Enum;Ljava/lang/Enum;)Ljava/util/EnumSet;

    move-result-object v0

    .line 163
    .local v0, "set":Ljava/util/EnumSet;, "Ljava/util/EnumSet<Lfx/java/enums/Enums$Simple;>;"
    new-instance v1, Ljava/util/EnumMap;

    const-class v2, Lfx/java/enums/Enums$Simple;

    invoke-direct {v1, v2}, Ljava/util/EnumMap;-><init>(Ljava/lang/Class;)V

    .line 164
    .local v1, "map":Ljava/util/EnumMap;, "Ljava/util/EnumMap<Lfx/java/enums/Enums$Simple;Ljava/lang/Integer;>;"
    sget-object v2, Lfx/java/enums/Enums$Simple;->B:Lfx/java/enums/Enums$Simple;

    const/4 v3, 0x2

    invoke-static {v3}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object v3

    invoke-virtual {v1, v2, v3}, Ljava/util/EnumMap;->put(Ljava/lang/Enum;Ljava/lang/Object;)Ljava/lang/Object;

    .line 165
    invoke-virtual {v0}, Ljava/util/EnumSet;->size()I

    move-result v2

    invoke-virtual {v1}, Ljava/util/EnumMap;->size()I

    move-result v3

    add-int/2addr v2, v3

    return v2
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
    .registers 10
    .param p0, "p"    # Lfx/java/enums/Enums$Planet;
    .param p1, "q"    # Lfx/java/enums/Enums$Planet;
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

    const/4 v4, 0x1

    goto :goto_0

    :cond_0
    const/4 v4, 0x0

    :goto_0
    invoke-virtual {p0}, Lfx/java/enums/Enums$Planet;->surfaceGravity()D

    move-result-wide v5

    new-instance v7, Ljava/lang/StringBuilder;

    invoke-direct {v7}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v7, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0, v3}, Ljava/lang/StringBuilder;->append(Z)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0, v4}, Ljava/lang/StringBuilder;->append(Z)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0, v5, v6}, Ljava/lang/StringBuilder;->append(D)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v0

    return-object v0
.end method

.method public static parse(Ljava/lang/String;)Lfx/java/enums/Enums$Simple;
    .registers 2
    .param p0, "s"    # Ljava/lang/String;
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

    move-result-object v0

    return-object v0
.end method

.method public static pick(Z)Lfx/java/enums/Enums$Op;
    .registers 2
    .param p0, "t"    # Z
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "t"
        }
    .end annotation

    .line 149
    if-eqz p0, :cond_0

    sget-object v0, Lfx/java/enums/Enums$Op;->PLUS:Lfx/java/enums/Enums$Op;

    goto :goto_0

    :cond_0
    sget-object v0, Lfx/java/enums/Enums$Op;->TIMES:Lfx/java/enums/Enums$Op;

    :goto_0
    return-object v0
.end method

.method public static switchOver(Lfx/java/enums/Enums$Simple;)I
    .registers 2
    .param p0, "s"    # Lfx/java/enums/Enums$Simple;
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

    move-result v0

    packed-switch v0, :pswitch_data_0

    .line 116
    const/4 v0, 0x0

    return v0

    .line 114
    :pswitch_0
    const/4 v0, 0x2

    return v0

    .line 112
    :pswitch_1
    const/4 v0, 0x1

    return v0

    nop

    :pswitch_data_0
    .packed-switch 0x0
        :pswitch_1
        :pswitch_0
    .end packed-switch
.end method

.method public static switchOverPlanet(Lfx/java/enums/Enums$Planet;)I
    .registers 2
    .param p0, "p"    # Lfx/java/enums/Enums$Planet;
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

    move-result v0

    packed-switch v0, :pswitch_data_0

    .line 130
    const/4 v0, 0x0

    return v0

    .line 124
    :pswitch_0
    const/4 v0, 0x3

    return v0

    .line 126
    :pswitch_1
    const/4 v0, 0x2

    return v0

    .line 128
    :pswitch_2
    const/4 v0, 0x1

    return v0

    nop

    :pswitch_data_0
    .packed-switch 0x0
        :pswitch_2
        :pswitch_1
        :pswitch_0
    .end packed-switch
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
    sget-object v0, Lfx/java/enums/Enums;->START:Lfx/java/enums/Enums$Mode;

    invoke-virtual {v0}, Lfx/java/enums/Enums$Mode;->run()V

    .line 175
    sget-object v0, Lfx/java/enums/Enums;->START:Lfx/java/enums/Enums$Mode;

    invoke-virtual {v0}, Lfx/java/enums/Enums$Mode;->flip()Lfx/java/enums/Enums$Mode;

    move-result-object v0

    return-object v0
.end method
