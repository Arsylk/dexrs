# The source of tests/data/expr_shapes.dex, assembled from this directory with smali 3.0.10:
#   java -cp "<jadx>/lib/*" com.android.tools.smali.smali.Main a --api 26 \
#       A.smali B.smali E.smali Kind.smali 'User$1.smali' 'User$2.smali' User.smali \
#       -o ../expr_shapes.dex
# Shapes of docs/DECOMPILE.md §8 that no fixture has, for tests/expr_passes.rs: a field
# read that name lookup would bind to a hiding field (legalise), javac's $SwitchMap$ enum
# switch, invoke-custom to StringConcatFactory.makeConcatWithConstants, and primitive
# class objects read from the box classes' TYPE fields next to fields that only look so.

.class public Lx/User;
.super Ljava/lang/Object;
.source "User.java"

.annotation system Ldalvik/annotation/MemberClasses;
    value = {
        Lx/User$1;,
        Lx/User$2;
    }
.end annotation

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method

# A.f read through a B: `b.f` would read B.f.
.method public static hidden(Lx/B;)I
    .registers 2
    iget v0, p0, Lx/A;->f:I
    return v0
.end method

# A.f through an A and B.f through a B: lookup finds the named field, nothing to cast.
.method public static plain(Lx/A;Lx/B;)I
    .registers 4
    iget v0, p0, Lx/A;->f:I
    iget v1, p1, Lx/B;->f:I
    add-int/2addr v0, v1
    return v0
.end method

# switch (e) { case A: return 10; case C: return 20; default: return -1; } as javac
# compiles it.
.method public static onE(Lx/E;)I
    .registers 3
    sget-object v0, Lx/User$1;->$SwitchMap$x$E:[I
    invoke-virtual {p0}, Lx/E;->ordinal()I
    move-result v1
    aget v0, v0, v1
    packed-switch v0, :pswitch_data
    const/4 v0, -0x1
    return v0
    :pswitch_1
    const/16 v0, 0xa
    return v0
    :pswitch_2
    const/16 v0, 0x14
    return v0
    :pswitch_data
    .packed-switch 0x1
        :pswitch_1
        :pswitch_2
    .end packed-switch
.end method

# A map switch with a case key (3) the map class never stores: left alone.
.method public static onEUnmapped(Lx/E;)I
    .registers 3
    sget-object v0, Lx/User$1;->$SwitchMap$x$E:[I
    invoke-virtual {p0}, Lx/E;->ordinal()I
    move-result v1
    aget v0, v0, v1
    sparse-switch v0, :sswitch_data
    const/4 v0, -0x1
    return v0
    :sswitch_1
    const/16 v0, 0xa
    return v0
    :sswitch_3
    const/16 v0, 0x1e
    return v0
    :sswitch_data
    .sparse-switch
        0x1 -> :sswitch_1
        0x3 -> :sswitch_3
    .end sparse-switch
.end method

# switch (e) as onE, through User$2, whose array tamper() changes: left alone.
.method public static onETampered(Lx/E;)I
    .registers 3
    sget-object v0, Lx/User$2;->$SwitchMap$x$E:[I
    invoke-virtual {p0}, Lx/E;->ordinal()I
    move-result v1
    aget v0, v0, v1
    packed-switch v0, :pswitch_data
    const/4 v0, -0x1
    return v0
    :pswitch_1
    const/16 v0, 0xa
    return v0
    :pswitch_2
    const/16 v0, 0x14
    return v0
    :pswitch_data
    .packed-switch 0x1
        :pswitch_1
        :pswitch_2
    .end packed-switch
.end method

# User$2.$SwitchMap$x$E[E.B.ordinal()] = 2: E.B now reaches the second case.
.method public static tamper()V
    .registers 3
    sget-object v0, Lx/User$2;->$SwitchMap$x$E:[I
    sget-object v1, Lx/E;->B:Lx/E;
    invoke-virtual {v1}, Lx/E;->ordinal()I
    move-result v1
    const/4 v2, 0x2
    aput v2, v0, v1
    return-void
.end method

# "x=" + i + ", " + s + "!" through makeConcatWithConstants (the constant "!" as a \2 tag).
.method public static concat(ILjava/lang/String;)Ljava/lang/String;
    .registers 3
    invoke-custom {p0, p1}, call_site_0("makeConcatWithConstants", (ILjava/lang/String;)Ljava/lang/String;, "x=\u0001, \u0001\u0002", "!")@Ljava/lang/invoke/StringConcatFactory;->makeConcatWithConstants(Ljava/lang/invoke/MethodHandles$Lookup;Ljava/lang/String;Ljava/lang/invoke/MethodType;Ljava/lang/String;[Ljava/lang/Object;)Ljava/lang/invoke/CallSite;
    move-result-object v0
    return-object v0
.end method

# Two operands first: an int and a char, so "" goes first: "" + i + c.
.method public static numbers(IC)Ljava/lang/String;
    .registers 3
    invoke-custom {p0, p1}, call_site_1("makeConcatWithConstants", (IC)Ljava/lang/String;, "\u0001\u0001")@Ljava/lang/invoke/StringConcatFactory;->makeConcatWithConstants(Ljava/lang/invoke/MethodHandles$Lookup;Ljava/lang/String;Ljava/lang/invoke/MethodType;Ljava/lang/String;[Ljava/lang/Object;)Ljava/lang/invoke/CallSite;
    move-result-object v0
    return-object v0
.end method

# A recipe with more argument tags than arguments: no concatenation it could be.
.method public static broken(ILjava/lang/String;)Ljava/lang/String;
    .registers 3
    invoke-custom {p0, p1}, call_site_2("makeConcatWithConstants", (ILjava/lang/String;)Ljava/lang/String;, "\u0001\u0001\u0001")@Ljava/lang/invoke/StringConcatFactory;->makeConcatWithConstants(Ljava/lang/invoke/MethodHandles$Lookup;Ljava/lang/String;Ljava/lang/invoke/MethodType;Ljava/lang/String;[Ljava/lang/Object;)Ljava/lang/invoke/CallSite;
    move-result-object v0
    return-object v0
.end method

# int.class and void.class as javac compiles them: the TYPE field of the box class.
.method public static intClass()Ljava/lang/Class;
    .registers 1
    sget-object v0, Ljava/lang/Integer;->TYPE:Ljava/lang/Class;
    return-object v0
.end method

.method public static voidClass()Ljava/lang/Class;
    .registers 1
    sget-object v0, Ljava/lang/Void;->TYPE:Ljava/lang/Class;
    return-object v0
.end method

# A TYPE field of a class that is no box class, and another field of a box class.
.method public static kindType()Ljava/lang/Class;
    .registers 1
    sget-object v0, Lx/Kind;->TYPE:Ljava/lang/Class;
    return-object v0
.end method

.method public static maxInt()I
    .registers 1
    sget v0, Ljava/lang/Integer;->MAX_VALUE:I
    return v0
.end method
