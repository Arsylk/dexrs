.class public Lfx/java/invokedynamic/InvokeDynamic;
.super Ljava/lang/Object;
.source "InvokeDynamic.java"


# annotations
.annotation system Ldalvik/annotation/MemberClasses;
    value = {
        Lfx/java/invokedynamic/InvokeDynamic$Mapper;
    }
.end annotation


# instance fields
.field base:I


# direct methods
.method private static synthetic $deserializeLambda$(Ljava/lang/invoke/SerializedLambda;)Ljava/lang/Object;
    .registers 3
    .param p0, "lambda"    # Ljava/lang/invoke/SerializedLambda;

    .line 17
    invoke-virtual {p0}, Ljava/lang/invoke/SerializedLambda;->getImplMethodName()Ljava/lang/String;

    move-result-object v0

    invoke-virtual {v0}, Ljava/lang/String;->hashCode()I

    move-result v1

    packed-switch v1, :pswitch_data_0

    :cond_0
    goto :goto_0

    :pswitch_0
    const-string v1, "lambda$serializable$bd0e88d2$1"

    invoke-virtual {v0, v1}, Ljava/lang/String;->equals(Ljava/lang/Object;)Z

    move-result v0

    if-eqz v0, :cond_0

    const/4 v0, 0x0

    goto :goto_1

    :goto_0
    const/4 v0, -0x1

    :goto_1
    packed-switch v0, :pswitch_data_1

    :cond_1
    goto :goto_2

    :pswitch_1
    invoke-virtual {p0}, Ljava/lang/invoke/SerializedLambda;->getImplMethodKind()I

    move-result v0

    const/4 v1, 0x6

    if-ne v0, v1, :cond_1

    invoke-virtual {p0}, Ljava/lang/invoke/SerializedLambda;->getFunctionalInterfaceClass()Ljava/lang/String;

    move-result-object v0

    const-string v1, "java/util/Comparator"

    invoke-virtual {v0, v1}, Ljava/lang/Object;->equals(Ljava/lang/Object;)Z

    move-result v0

    if-eqz v0, :cond_1

    invoke-virtual {p0}, Ljava/lang/invoke/SerializedLambda;->getFunctionalInterfaceMethodName()Ljava/lang/String;

    move-result-object v0

    const-string v1, "compare"

    invoke-virtual {v0, v1}, Ljava/lang/Object;->equals(Ljava/lang/Object;)Z

    move-result v0

    if-eqz v0, :cond_1

    invoke-virtual {p0}, Ljava/lang/invoke/SerializedLambda;->getFunctionalInterfaceMethodSignature()Ljava/lang/String;

    move-result-object v0

    const-string v1, "(Ljava/lang/Object;Ljava/lang/Object;)I"

    invoke-virtual {v0, v1}, Ljava/lang/Object;->equals(Ljava/lang/Object;)Z

    move-result v0

    if-eqz v0, :cond_1

    invoke-virtual {p0}, Ljava/lang/invoke/SerializedLambda;->getImplClass()Ljava/lang/String;

    move-result-object v0

    const-string v1, "fx/java/invokedynamic/InvokeDynamic"

    invoke-virtual {v0, v1}, Ljava/lang/Object;->equals(Ljava/lang/Object;)Z

    move-result v0

    if-eqz v0, :cond_1

    invoke-virtual {p0}, Ljava/lang/invoke/SerializedLambda;->getImplMethodSignature()Ljava/lang/String;

    move-result-object v0

    const-string v1, "(Ljava/lang/String;Ljava/lang/String;)I"

    invoke-virtual {v0, v1}, Ljava/lang/Object;->equals(Ljava/lang/Object;)Z

    move-result v0

    if-eqz v0, :cond_1

    invoke-custom {}, call_site_0("compare", ()Ljava/util/Comparator;, (Ljava/lang/Object;Ljava/lang/Object;)I, invoke-static@Lfx/java/invokedynamic/InvokeDynamic;->lambda$serializable$bd0e88d2$1(Ljava/lang/String;Ljava/lang/String;)I, (Ljava/lang/String;Ljava/lang/String;)I, 0x5, 0x0)@Ljava/lang/invoke/LambdaMetafactory;->altMetafactory(Ljava/lang/invoke/MethodHandles$Lookup;Ljava/lang/String;Ljava/lang/invoke/MethodType;[Ljava/lang/Object;)Ljava/lang/invoke/CallSite;

    move-result-object v0

    return-object v0

    :goto_2
    new-instance v0, Ljava/lang/IllegalArgumentException;

    const-string v1, "Invalid lambda deserialization"

    invoke-direct {v0, v1}, Ljava/lang/IllegalArgumentException;-><init>(Ljava/lang/String;)V

    throw v0

    nop

    :pswitch_data_0
    .packed-switch 0x64acfbfa
        :pswitch_0
    .end packed-switch

    :pswitch_data_1
    .packed-switch 0x0
        :pswitch_1
    .end packed-switch
.end method

.method public constructor <init>()V
    .registers 2

    .line 17
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 19
    const/4 v0, 0x3

    iput v0, p0, Lfx/java/invokedynamic/InvokeDynamic;->base:I

    return-void
.end method

.method public static arrayConstructor()Ljava/util/function/Function;
    .registers 1
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "()",
            "Ljava/util/function/Function<",
            "Ljava/lang/Integer;",
            "[J>;"
        }
    .end annotation

    .line 61
    invoke-custom {}, call_site_1("apply", ()Ljava/util/function/Function;, (Ljava/lang/Object;)Ljava/lang/Object;, invoke-static@Lfx/java/invokedynamic/InvokeDynamic;->lambda$arrayConstructor$0(Ljava/lang/Integer;)[J, (Ljava/lang/Integer;)[J)@Ljava/lang/invoke/LambdaMetafactory;->metafactory(Ljava/lang/invoke/MethodHandles$Lookup;Ljava/lang/String;Ljava/lang/invoke/MethodType;Ljava/lang/invoke/MethodType;Ljava/lang/invoke/MethodHandle;Ljava/lang/invoke/MethodType;)Ljava/lang/invoke/CallSite;

    move-result-object v0

    return-object v0
.end method

.method public static block()Ljava/util/function/IntUnaryOperator;
    .registers 1

    .line 81
    invoke-custom {}, call_site_2("applyAsInt", ()Ljava/util/function/IntUnaryOperator;, (I)I, invoke-static@Lfx/java/invokedynamic/InvokeDynamic;->lambda$block$0(I)I, (I)I)@Ljava/lang/invoke/LambdaMetafactory;->metafactory(Ljava/lang/invoke/MethodHandles$Lookup;Ljava/lang/String;Ljava/lang/invoke/MethodType;Ljava/lang/invoke/MethodType;Ljava/lang/invoke/MethodHandle;Ljava/lang/invoke/MethodType;)Ljava/lang/invoke/CallSite;

    move-result-object v0

    return-object v0
.end method

.method public static capturing(I)Ljava/util/function/IntUnaryOperator;
    .registers 2
    .param p0, "k"    # I
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "k"
        }
    .end annotation

    .line 31
    invoke-custom {p0}, call_site_4("applyAsInt", (I)Ljava/util/function/IntUnaryOperator;, (I)I, invoke-static@Lfx/java/invokedynamic/InvokeDynamic;->lambda$capturing$0(II)I, (I)I)@Ljava/lang/invoke/LambdaMetafactory;->metafactory(Ljava/lang/invoke/MethodHandles$Lookup;Ljava/lang/String;Ljava/lang/invoke/MethodType;Ljava/lang/invoke/MethodType;Ljava/lang/invoke/MethodHandle;Ljava/lang/invoke/MethodType;)Ljava/lang/invoke/CallSite;

    move-result-object v0

    return-object v0
.end method

.method public static compose(Ljava/util/function/IntUnaryOperator;Ljava/util/function/IntUnaryOperator;)Ljava/util/function/IntUnaryOperator;
    .registers 3
    .param p0, "f"    # Ljava/util/function/IntUnaryOperator;
    .param p1, "g"    # Ljava/util/function/IntUnaryOperator;
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "f",
            "g"
        }
    .end annotation

    .line 76
    invoke-custom {p1, p0}, call_site_5("applyAsInt", (Ljava/util/function/IntUnaryOperator;Ljava/util/function/IntUnaryOperator;)Ljava/util/function/IntUnaryOperator;, (I)I, invoke-static@Lfx/java/invokedynamic/InvokeDynamic;->lambda$compose$0(Ljava/util/function/IntUnaryOperator;Ljava/util/function/IntUnaryOperator;I)I, (I)I)@Ljava/lang/invoke/LambdaMetafactory;->metafactory(Ljava/lang/invoke/MethodHandles$Lookup;Ljava/lang/String;Ljava/lang/invoke/MethodType;Ljava/lang/invoke/MethodType;Ljava/lang/invoke/MethodHandle;Ljava/lang/invoke/MethodType;)Ljava/lang/invoke/CallSite;

    move-result-object v0

    return-object v0
.end method

.method public static constructor()Ljava/util/function/Supplier;
    .registers 1
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "()",
            "Ljava/util/function/Supplier<",
            "Lfx/java/invokedynamic/InvokeDynamic;",
            ">;"
        }
    .end annotation

    .line 56
    invoke-custom {}, call_site_6("get", ()Ljava/util/function/Supplier;, ()Ljava/lang/Object;, invoke-constructor@Lfx/java/invokedynamic/InvokeDynamic;-><init>()V, ()Lfx/java/invokedynamic/InvokeDynamic;)@Ljava/lang/invoke/LambdaMetafactory;->metafactory(Ljava/lang/invoke/MethodHandles$Lookup;Ljava/lang/String;Ljava/lang/invoke/MethodType;Ljava/lang/invoke/MethodType;Ljava/lang/invoke/MethodHandle;Ljava/lang/invoke/MethodType;)Ljava/lang/invoke/CallSite;

    move-result-object v0

    return-object v0
.end method

.method public static generic()Lfx/java/invokedynamic/InvokeDynamic$Mapper;
    .registers 1
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "()",
            "Lfx/java/invokedynamic/InvokeDynamic$Mapper<",
            "Ljava/lang/String;",
            "Ljava/lang/Integer;",
            ">;"
        }
    .end annotation

    .line 96
    invoke-custom {}, call_site_7("map", ()Lfx/java/invokedynamic/InvokeDynamic$Mapper;, (Ljava/lang/Object;)Ljava/lang/Object;, invoke-static@Lfx/java/invokedynamic/InvokeDynamic;->lambda$generic$0(Ljava/lang/String;)Ljava/lang/Integer;, (Ljava/lang/String;)Ljava/lang/Integer;)@Ljava/lang/invoke/LambdaMetafactory;->metafactory(Ljava/lang/invoke/MethodHandles$Lookup;Ljava/lang/String;Ljava/lang/invoke/MethodType;Ljava/lang/invoke/MethodType;Ljava/lang/invoke/MethodHandle;Ljava/lang/invoke/MethodType;)Ljava/lang/invoke/CallSite;

    move-result-object v0

    return-object v0
.end method

.method private static synthetic lambda$arrayConstructor$0(Ljava/lang/Integer;)[J
    .registers 2
    .param p0, "x$0"    # Ljava/lang/Integer;

    .line 61
    invoke-virtual {p0}, Ljava/lang/Integer;->intValue()I

    move-result v0

    new-array v0, v0, [J

    return-object v0
.end method

.method private static synthetic lambda$block$0(I)I
    .registers 3
    .param p0, "x"    # I

    .line 82
    mul-int v0, p0, p0

    .line 83
    .local v0, "y":I
    const/16 v1, 0x64

    if-le v0, v1, :cond_0

    .line 84
    return v1

    .line 86
    :cond_0
    return v0
.end method

.method private static synthetic lambda$capturing$0(II)I
    .registers 3
    .param p0, "k"    # I
    .param p1, "x"    # I

    .line 31
    add-int v0, p1, p0

    return v0
.end method

.method private static synthetic lambda$compose$0(Ljava/util/function/IntUnaryOperator;Ljava/util/function/IntUnaryOperator;I)I
    .registers 4
    .param p0, "g"    # Ljava/util/function/IntUnaryOperator;
    .param p1, "f"    # Ljava/util/function/IntUnaryOperator;
    .param p2, "x"    # I

    .line 76
    invoke-interface {p1, p2}, Ljava/util/function/IntUnaryOperator;->applyAsInt(I)I

    move-result v0

    invoke-interface {p0, v0}, Ljava/util/function/IntUnaryOperator;->applyAsInt(I)I

    move-result v0

    return v0
.end method

.method private static synthetic lambda$generic$0(Ljava/lang/String;)Ljava/lang/Integer;
    .registers 3
    .param p0, "s"    # Ljava/lang/String;

    .line 96
    invoke-virtual {p0}, Ljava/lang/String;->isEmpty()Z

    move-result v0

    const/4 v1, 0x0

    if-eqz v0, :cond_0

    goto :goto_0

    :cond_0
    invoke-virtual {p0, v1}, Ljava/lang/String;->charAt(I)C

    move-result v1

    :goto_0
    invoke-static {v1}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object v0

    return-object v0
.end method

.method private static synthetic lambda$multiCapture$0(Ljava/lang/String;IJD)Ljava/lang/String;
    .registers 7
    .param p0, "d"    # Ljava/lang/String;
    .param p1, "a"    # I
    .param p2, "b"    # J
    .param p4, "c"    # D

    .line 71
    new-instance v0, Ljava/lang/StringBuilder;

    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v0, p0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0, p1}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0, p2, p3}, Ljava/lang/StringBuilder;->append(J)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0, p4, p5}, Ljava/lang/StringBuilder;->append(D)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v0

    return-object v0
.end method

.method private static synthetic lambda$nonCapturing$0(II)I
    .registers 4
    .param p0, "a"    # I
    .param p1, "b"    # I

    .line 36
    mul-int v0, p0, p1

    invoke-static {p0}, Lfx/java/invokedynamic/InvokeDynamic;->twice(I)I

    move-result v1

    add-int/2addr v0, v1

    return v0
.end method

.method private static synthetic lambda$serializable$bd0e88d2$1(Ljava/lang/String;Ljava/lang/String;)I
    .registers 4
    .param p0, "a"    # Ljava/lang/String;
    .param p1, "b"    # Ljava/lang/String;

    .line 66
    invoke-virtual {p0}, Ljava/lang/String;->length()I

    move-result v0

    invoke-virtual {p1}, Ljava/lang/String;->length()I

    move-result v1

    sub-int/2addr v0, v1

    return v0
.end method

.method public static multiCapture(IJDLjava/lang/String;)Ljava/util/function/Supplier;
    .registers 9
    .param p0, "a"    # I
    .param p1, "b"    # J
    .param p3, "c"    # D
    .param p5, "d"    # Ljava/lang/String;
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0,
            0x0,
            0x0
        }
        names = {
            "a",
            "b",
            "c",
            "d"
        }
    .end annotation

    .annotation system Ldalvik/annotation/Signature;
        value = {
            "(IJD",
            "Ljava/lang/String;",
            ")",
            "Ljava/util/function/Supplier<",
            "Ljava/lang/String;",
            ">;"
        }
    .end annotation

    .line 71
    move-wide v1, p1

    move p1, p0

    move-object p0, p5

    move-wide p4, p3

    move-wide p2, v1

    .end local p3    # "c":D
    .end local p5    # "d":Ljava/lang/String;
    .local p0, "d":Ljava/lang/String;
    .local p1, "a":I
    .local p2, "b":J
    .local p4, "c":D
    invoke-custom/range {p0 .. p5}, call_site_8("get", (Ljava/lang/String;IJD)Ljava/util/function/Supplier;, ()Ljava/lang/Object;, invoke-static@Lfx/java/invokedynamic/InvokeDynamic;->lambda$multiCapture$0(Ljava/lang/String;IJD)Ljava/lang/String;, ()Ljava/lang/String;)@Ljava/lang/invoke/LambdaMetafactory;->metafactory(Ljava/lang/invoke/MethodHandles$Lookup;Ljava/lang/String;Ljava/lang/invoke/MethodType;Ljava/lang/invoke/MethodType;Ljava/lang/invoke/MethodHandle;Ljava/lang/invoke/MethodType;)Ljava/lang/invoke/CallSite;

    move-result-object v0

    return-object v0
.end method

.method public static nonCapturing()Ljava/util/function/IntBinaryOperator;
    .registers 1

    .line 36
    invoke-custom {}, call_site_9("applyAsInt", ()Ljava/util/function/IntBinaryOperator;, (II)I, invoke-static@Lfx/java/invokedynamic/InvokeDynamic;->lambda$nonCapturing$0(II)I, (II)I)@Ljava/lang/invoke/LambdaMetafactory;->metafactory(Ljava/lang/invoke/MethodHandles$Lookup;Ljava/lang/String;Ljava/lang/invoke/MethodType;Ljava/lang/invoke/MethodType;Ljava/lang/invoke/MethodHandle;Ljava/lang/invoke/MethodType;)Ljava/lang/invoke/CallSite;

    move-result-object v0

    return-object v0
.end method

.method public static serializable()Ljava/util/Comparator;
    .registers 1
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "()",
            "Ljava/util/Comparator<",
            "Ljava/lang/String;",
            ">;"
        }
    .end annotation

    .line 66
    invoke-custom {}, call_site_10("compare", ()Ljava/util/Comparator;, (Ljava/lang/Object;Ljava/lang/Object;)I, invoke-static@Lfx/java/invokedynamic/InvokeDynamic;->lambda$serializable$bd0e88d2$1(Ljava/lang/String;Ljava/lang/String;)I, (Ljava/lang/String;Ljava/lang/String;)I, 0x5, 0x0)@Ljava/lang/invoke/LambdaMetafactory;->altMetafactory(Ljava/lang/invoke/MethodHandles$Lookup;Ljava/lang/String;Ljava/lang/invoke/MethodType;[Ljava/lang/Object;)Ljava/lang/invoke/CallSite;

    move-result-object v0

    check-cast v0, Ljava/io/Serializable;

    check-cast v0, Ljava/util/Comparator;

    return-object v0
.end method

.method public static staticRef()Ljava/util/function/BiFunction;
    .registers 1
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "()",
            "Ljava/util/function/BiFunction<",
            "Ljava/lang/Integer;",
            "Ljava/lang/Integer;",
            "Ljava/lang/Integer;",
            ">;"
        }
    .end annotation

    .line 51
    invoke-custom {}, call_site_11("apply", ()Ljava/util/function/BiFunction;, (Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;, invoke-static@Ljava/lang/Integer;->sum(II)I, (Ljava/lang/Integer;Ljava/lang/Integer;)Ljava/lang/Integer;)@Ljava/lang/invoke/LambdaMetafactory;->metafactory(Ljava/lang/invoke/MethodHandles$Lookup;Ljava/lang/String;Ljava/lang/invoke/MethodType;Ljava/lang/invoke/MethodType;Ljava/lang/invoke/MethodHandle;Ljava/lang/invoke/MethodType;)Ljava/lang/invoke/CallSite;

    move-result-object v0

    return-object v0
.end method

.method static twice(I)I
    .registers 2
    .param p0, "x"    # I
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "x"
        }
    .end annotation

    .line 26
    mul-int/lit8 v0, p0, 0x2

    return v0
.end method

.method public static unbound()Ljava/util/function/Function;
    .registers 1
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "()",
            "Ljava/util/function/Function<",
            "Ljava/lang/String;",
            "Ljava/lang/Integer;",
            ">;"
        }
    .end annotation

    .line 46
    invoke-custom {}, call_site_12("apply", ()Ljava/util/function/Function;, (Ljava/lang/Object;)Ljava/lang/Object;, invoke-instance@Ljava/lang/String;->length()I, (Ljava/lang/String;)Ljava/lang/Integer;)@Ljava/lang/invoke/LambdaMetafactory;->metafactory(Ljava/lang/invoke/MethodHandles$Lookup;Ljava/lang/String;Ljava/lang/invoke/MethodType;Ljava/lang/invoke/MethodType;Ljava/lang/invoke/MethodHandle;Ljava/lang/invoke/MethodType;)Ljava/lang/invoke/CallSite;

    move-result-object v0

    return-object v0
.end method

.method public static useAll(Lfx/java/invokedynamic/InvokeDynamic;)I
    .registers 9
    .param p0, "self"    # Lfx/java/invokedynamic/InvokeDynamic;
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "self"
        }
    .end annotation

    .line 101
    const/4 v0, 0x1

    invoke-static {v0}, Lfx/java/invokedynamic/InvokeDynamic;->capturing(I)Ljava/util/function/IntUnaryOperator;

    move-result-object v1

    const/4 v2, 0x2

    invoke-interface {v1, v2}, Ljava/util/function/IntUnaryOperator;->applyAsInt(I)I

    move-result v1

    .line 102
    .local v1, "r":I
    invoke-static {}, Lfx/java/invokedynamic/InvokeDynamic;->nonCapturing()Ljava/util/function/IntBinaryOperator;

    move-result-object v3

    const/4 v4, 0x3

    const/4 v5, 0x4

    invoke-interface {v3, v4, v5}, Ljava/util/function/IntBinaryOperator;->applyAsInt(II)I

    move-result v3

    add-int/2addr v1, v3

    .line 103
    invoke-virtual {p0}, Lfx/java/invokedynamic/InvokeDynamic;->bound()Ljava/util/function/IntSupplier;

    move-result-object v3

    invoke-interface {v3}, Ljava/util/function/IntSupplier;->getAsInt()I

    move-result v3

    add-int/2addr v1, v3

    .line 104
    invoke-static {}, Lfx/java/invokedynamic/InvokeDynamic;->unbound()Ljava/util/function/Function;

    move-result-object v3

    const-string v4, "five"

    invoke-interface {v3, v4}, Ljava/util/function/Function;->apply(Ljava/lang/Object;)Ljava/lang/Object;

    move-result-object v3

    check-cast v3, Ljava/lang/Integer;

    invoke-virtual {v3}, Ljava/lang/Integer;->intValue()I

    move-result v3

    add-int/2addr v1, v3

    .line 105
    invoke-static {}, Lfx/java/invokedynamic/InvokeDynamic;->staticRef()Ljava/util/function/BiFunction;

    move-result-object v3

    const/4 v4, 0x6

    invoke-static {v4}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object v4

    const/4 v5, 0x7

    invoke-static {v5}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object v5

    invoke-interface {v3, v4, v5}, Ljava/util/function/BiFunction;->apply(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;

    move-result-object v3

    check-cast v3, Ljava/lang/Integer;

    invoke-virtual {v3}, Ljava/lang/Integer;->intValue()I

    move-result v3

    add-int/2addr v1, v3

    .line 106
    invoke-static {}, Lfx/java/invokedynamic/InvokeDynamic;->constructor()Ljava/util/function/Supplier;

    move-result-object v3

    invoke-interface {v3}, Ljava/util/function/Supplier;->get()Ljava/lang/Object;

    move-result-object v3

    check-cast v3, Lfx/java/invokedynamic/InvokeDynamic;

    iget v3, v3, Lfx/java/invokedynamic/InvokeDynamic;->base:I

    add-int/2addr v1, v3

    .line 107
    invoke-static {}, Lfx/java/invokedynamic/InvokeDynamic;->arrayConstructor()Ljava/util/function/Function;

    move-result-object v3

    invoke-static {v2}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object v2

    invoke-interface {v3, v2}, Ljava/util/function/Function;->apply(Ljava/lang/Object;)Ljava/lang/Object;

    move-result-object v2

    check-cast v2, [J

    array-length v2, v2

    add-int/2addr v1, v2

    .line 108
    invoke-static {}, Lfx/java/invokedynamic/InvokeDynamic;->serializable()Ljava/util/Comparator;

    move-result-object v2

    const-string v3, "a"

    const-string v4, "bb"

    invoke-interface {v2, v3, v4}, Ljava/util/Comparator;->compare(Ljava/lang/Object;Ljava/lang/Object;)I

    move-result v2

    add-int/2addr v1, v2

    .line 109
    const-wide/high16 v5, 0x4008000000000000L    # 3.0

    const-string v7, "4"

    const/4 v2, 0x1

    const-wide/16 v3, 0x2

    invoke-static/range {v2 .. v7}, Lfx/java/invokedynamic/InvokeDynamic;->multiCapture(IJDLjava/lang/String;)Ljava/util/function/Supplier;

    move-result-object v2

    invoke-interface {v2}, Ljava/util/function/Supplier;->get()Ljava/lang/Object;

    move-result-object v2

    check-cast v2, Ljava/lang/String;

    invoke-virtual {v2}, Ljava/lang/String;->length()I

    move-result v2

    add-int/2addr v1, v2

    .line 110
    invoke-static {v0}, Lfx/java/invokedynamic/InvokeDynamic;->capturing(I)Ljava/util/function/IntUnaryOperator;

    move-result-object v0

    invoke-static {}, Lfx/java/invokedynamic/InvokeDynamic;->block()Ljava/util/function/IntUnaryOperator;

    move-result-object v2

    invoke-static {v0, v2}, Lfx/java/invokedynamic/InvokeDynamic;->compose(Ljava/util/function/IntUnaryOperator;Ljava/util/function/IntUnaryOperator;)Ljava/util/function/IntUnaryOperator;

    move-result-object v0

    const/4 v2, 0x5

    invoke-interface {v0, v2}, Ljava/util/function/IntUnaryOperator;->applyAsInt(I)I

    move-result v0

    add-int/2addr v1, v0

    .line 111
    invoke-static {}, Lfx/java/invokedynamic/InvokeDynamic;->generic()Lfx/java/invokedynamic/InvokeDynamic$Mapper;

    move-result-object v0

    const-string v2, "x"

    invoke-interface {v0, v2}, Lfx/java/invokedynamic/InvokeDynamic$Mapper;->map(Ljava/lang/Object;)Ljava/lang/Object;

    move-result-object v0

    check-cast v0, Ljava/lang/Integer;

    invoke-virtual {v0}, Ljava/lang/Integer;->intValue()I

    move-result v0

    add-int/2addr v1, v0

    .line 112
    return v1
.end method


# virtual methods
.method public bound()Ljava/util/function/IntSupplier;
    .registers 2

    .line 41
    invoke-custom {p0}, call_site_3("getAsInt", (Lfx/java/invokedynamic/InvokeDynamic;)Ljava/util/function/IntSupplier;, ()I, invoke-instance@Lfx/java/invokedynamic/InvokeDynamic;->get()I, ()I)@Ljava/lang/invoke/LambdaMetafactory;->metafactory(Ljava/lang/invoke/MethodHandles$Lookup;Ljava/lang/String;Ljava/lang/invoke/MethodType;Ljava/lang/invoke/MethodType;Ljava/lang/invoke/MethodHandle;Ljava/lang/invoke/MethodType;)Ljava/lang/invoke/CallSite;

    move-result-object v0

    return-object v0
.end method

.method get()I
    .registers 2

    .line 22
    iget v0, p0, Lfx/java/invokedynamic/InvokeDynamic;->base:I

    return v0
.end method
